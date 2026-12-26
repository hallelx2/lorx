//! From a workflow to what runs (HAL-1505): each job's matrix expanded into instances, the jobs a
//! trigger leaves out (paths, branches, `if`, schedules) set aside with the reason, and the rest
//! ordered into levels, each level's jobs able to run together once the levels before it pass.

use std::collections::{BTreeMap, BTreeSet};

use indexmap::IndexMap;
use serde::Serialize;

use crate::workflow::{Job, Problem, Severity, Workflow};

/// What set the run off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Trigger {
    /// A push to `branch`. `changed`: the files it changed (`None`: treat everything as changed).
    Push {
        branch: String,
        changed: Option<Vec<String>>,
    },
    /// A change request opened or moved on (HAL-1737): its head branch, `branch`, and the files
    /// its whole change touches, against where it left its base (`None`: everything). Jobs run
    /// as on a push to the head branch: a job kept to `branches: [main]` (a deploy, say) does not
    /// run for a request into main.
    ChangeRequest {
        branch: String,
        changed: Option<Vec<String>>,
    },
    /// A schedule firing: only the scheduled job runs (with what it needs).
    Schedule { job: String },
    /// Asked for by name (`bit run a b`), with what they need; filters do not apply.
    Manual { jobs: Vec<String>, branch: String },
}

impl Trigger {
    fn event(&self) -> &'static str {
        match self {
            Trigger::Push { .. } => "push",
            Trigger::ChangeRequest { .. } => "change_request",
            Trigger::Schedule { .. } => "schedule",
            Trigger::Manual { .. } => "manual",
        }
    }

    fn branch(&self) -> Option<&str> {
        match self {
            Trigger::Push { branch, .. }
            | Trigger::ChangeRequest { branch, .. }
            | Trigger::Manual { branch, .. } => Some(branch),
            Trigger::Schedule { .. } => None,
        }
    }
}

/// One run of a job: the job with one combination of its matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Instance {
    /// `test`, or `test (os=linux)`.
    pub id: String,
    pub job: String,
    pub matrix: BTreeMap<String, String>,
    /// Instances that must pass first.
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub job: String,
    /// Why it does not run for this trigger.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Facts {
    /// Instances a push to the default branch that changes everything would run.
    pub jobs_per_push: usize,
    /// Levels in that plan.
    pub longest_chain: usize,
    pub path_filtered: usize,
    pub scheduled: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub levels: Vec<Vec<Instance>>,
    pub skipped: Vec<Skipped>,
    /// Scheduled jobs and their schedules (they run on their schedule, not on pushes).
    pub scheduled: Vec<(String, String)>,
    pub problems: Vec<Problem>,
}

impl Plan {
    pub fn instances(&self) -> impl Iterator<Item = &Instance> {
        self.levels.iter().flatten()
    }
}

/// The most instances one job's matrix may expand into. A larger matrix is refused so a
/// workflow cannot make the planner (or the server that stores every instance) allocate
/// without bound.
pub const MAX_MATRIX: usize = 256;

/// How many combinations `job`'s matrix makes (1 without one). `Err` when the product
/// overflows `usize` or is larger than [`MAX_MATRIX`].
pub fn matrix_len(job: &Job) -> Result<usize, String> {
    if job.matrix.is_empty() {
        return Ok(1);
    }
    let mut n = 1usize;
    for values in job.matrix.values() {
        // An axis with no values is already a parse error; treat it as 1 so a later axis
        // still multiplies, and the job is not silently dropped here.
        let k = values.len().max(1);
        n = n.checked_mul(k).ok_or_else(|| {
            format!(
                "{}'s matrix is too large to count (more combinations than this machine can number).",
                job.name
            )
        })?;
        if n > MAX_MATRIX {
            return Err(format!(
                "{}'s matrix expands to {n} instances, more than the {MAX_MATRIX} allowed.",
                job.name
            ));
        }
    }
    Ok(n)
}

/// Every combination of a job's matrix, in the order written (the first axis varies slowest).
/// A matrix larger than [`MAX_MATRIX`] expands to nothing: [`plan`] reports it as an error
/// first, and this guard keeps a caller that skipped that check from allocating without bound.
pub fn expand(job: &Job) -> Vec<BTreeMap<String, String>> {
    if matrix_len(job).is_err() {
        return Vec::new();
    }
    let mut combos = vec![BTreeMap::new()];
    for (axis, values) in &job.matrix {
        let mut next = Vec::new();
        for c in &combos {
            for v in values {
                let mut c = c.clone();
                c.insert(axis.clone(), v.clone());
                next.push(c);
            }
        }
        if !next.is_empty() {
            combos = next;
        }
    }
    combos
}

fn instance_id(
    job: &str,
    combo: &BTreeMap<String, String>,
    axes: &IndexMap<String, Vec<String>>,
) -> String {
    if combo.is_empty() {
        return job.to_owned();
    }
    // Axes in the order written, not alphabetical.
    let parts: Vec<String> = axes
        .keys()
        .filter_map(|a| combo.get(a).map(|v| format!("{a}={v}")))
        .collect();
    format!("{job} ({})", parts.join(", "))
}

fn matches_any(globs: &[String], candidates: &[String]) -> bool {
    let mut b = globset::GlobSetBuilder::new();
    for g in globs {
        if let Ok(glob) = globset::GlobBuilder::new(g).literal_separator(true).build() {
            b.add(glob);
        }
    }
    let Ok(set) = b.build() else { return false };
    candidates.iter().any(|c| set.is_match(c))
}

/// Plans `workflow` for `trigger`.
pub fn plan(workflow: &Workflow, trigger: &Trigger) -> Plan {
    let mut problems = Vec::new();
    let mut skipped = Vec::new();
    let scheduled: Vec<(String, String)> = workflow
        .jobs
        .values()
        .filter_map(|j| j.schedule.clone().map(|s| (j.name.clone(), s)))
        .collect();

    // Which jobs take part: named ones and all they need, transitively (manual, schedule), or
    // every job a push runs.
    let wanted: BTreeSet<String> = match trigger {
        Trigger::Manual { jobs, .. } => closure(workflow, jobs),
        Trigger::Schedule { job } => closure(workflow, std::slice::from_ref(job)),
        Trigger::Push { .. } | Trigger::ChangeRequest { .. } => workflow
            .jobs
            .values()
            .filter(|j| j.schedule.is_none())
            .map(|j| j.name.clone())
            .collect(),
    };

    let mut runs: Vec<&Job> = Vec::new();
    for j in workflow.jobs.values().filter(|j| wanted.contains(&j.name)) {
        if let Trigger::Push { branch, changed } | Trigger::ChangeRequest { branch, changed } =
            trigger
        {
            if let Some(branches) = &j.branches
                && !matches_any(branches, std::slice::from_ref(branch))
            {
                skipped.push(Skipped {
                    job: j.name.clone(),
                    reason: format!(
                        "{branch} is not one of its branches ({})",
                        branches.join(", ")
                    ),
                });
                continue;
            }
            if let (Some(paths), Some(changed)) = (&j.paths, changed)
                && !matches_any(paths, changed)
            {
                skipped.push(Skipped {
                    job: j.name.clone(),
                    reason: format!("nothing changed under {}", paths.join(", ")),
                });
                continue;
            }
        }
        if let Some(cond) = &j.condition {
            match crate::condition::eval(cond, trigger.event(), trigger.branch()) {
                Ok(true) => {}
                Ok(false) => {
                    skipped.push(Skipped {
                        job: j.name.clone(),
                        reason: format!("its condition is false: {cond}"),
                    });
                    continue;
                }
                Err(e) => {
                    problems.push(Problem {
                        severity: Severity::Error,
                        line: j.line,
                        column: 1,
                        message: format!("{}'s condition “{cond}”: {e}", j.name),
                    });
                    continue;
                }
            }
        }
        if let Err(message) = matrix_len(j) {
            problems.push(Problem {
                severity: Severity::Error,
                line: j.line,
                column: 1,
                message,
            });
            continue;
        }
        runs.push(j);
    }

    // Levels over jobs (a job's instances share its level). A need that is not running (left
    // out by a filter, scheduled, or not in the file) is not waited for.
    let running: BTreeSet<&str> = runs.iter().map(|j| j.name.as_str()).collect();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut job_levels: Vec<Vec<&Job>> = Vec::new();
    while done.len() < runs.len() {
        let ready: Vec<&Job> = runs
            .iter()
            .copied()
            .filter(|j| !done.contains(j.name.as_str()))
            .filter(|j| {
                j.needs
                    .iter()
                    .all(|(n, _)| done.contains(n.as_str()) || !running.contains(n.as_str()))
            })
            .collect();
        if ready.is_empty() {
            let left: Vec<&Job> = runs
                .iter()
                .copied()
                .filter(|j| !done.contains(j.name.as_str()))
                .collect();
            problems.push(Problem {
                severity: Severity::Error,
                line: left[0].line,
                column: 1,
                message: format!(
                    "These jobs need each other, so none can start: {}.",
                    left.iter()
                        .map(|j| j.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
            break;
        }
        for j in &ready {
            done.insert(&j.name);
        }
        job_levels.push(ready);
    }

    let ids = |j: &Job| -> Vec<String> {
        expand(j)
            .iter()
            .map(|c| instance_id(&j.name, c, &j.matrix))
            .collect()
    };
    let levels = job_levels
        .into_iter()
        .map(|level| {
            level
                .into_iter()
                .flat_map(|j| {
                    let needs: Vec<String> = j
                        .needs
                        .iter()
                        .filter(|(n, _)| running.contains(n.as_str()))
                        .filter_map(|(n, _)| workflow.jobs.get(n))
                        .flat_map(ids)
                        .collect();
                    expand(j).into_iter().map(move |combo| Instance {
                        id: instance_id(&j.name, &combo, &j.matrix),
                        job: j.name.clone(),
                        matrix: combo,
                        needs: needs.clone(),
                    })
                })
                .collect()
        })
        .collect();
    Plan {
        levels,
        skipped,
        scheduled,
        problems,
    }
}

/// `jobs` and everything they need, transitively.
fn closure(workflow: &Workflow, jobs: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut todo: Vec<String> = jobs.to_vec();
    while let Some(n) = todo.pop() {
        if !out.insert(n.clone()) {
            continue;
        }
        if let Some(j) = workflow.jobs.get(&n) {
            todo.extend(j.needs.iter().map(|(n, _)| n.clone()));
        }
    }
    out
}

/// The editor's facts: what a push that changes everything runs.
pub fn facts(workflow: &Workflow) -> Facts {
    let p = plan(
        workflow,
        &Trigger::Push {
            branch: String::new(),
            changed: None,
        },
    );
    Facts {
        jobs_per_push: p.instances().count(),
        longest_chain: p.levels.len(),
        path_filtered: workflow.jobs.values().filter(|j| j.paths.is_some()).count(),
        scheduled: p.scheduled.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::parse;

    const SAMPLE: &str = include_str!("../tests/fixtures/design-sample.yml");

    fn level_ids(p: &Plan) -> Vec<Vec<&str>> {
        p.levels
            .iter()
            .map(|l| l.iter().map(|i| i.id.as_str()).collect())
            .collect()
    }

    #[test]
    fn the_sample_plans_into_the_editors_levels() {
        let w = parse(SAMPLE).workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(
            level_ids(&p),
            vec![
                vec!["fmt", "clippy"],
                vec!["test (os=linux)", "test (os=macos)"],
                vec!["build-bit"],
            ]
        );
        assert_eq!(
            p.scheduled,
            vec![("nightly".to_owned(), "0 3 * * *".to_owned())]
        );
        assert_eq!(
            p.levels[2][0].needs,
            ["clippy", "test (os=linux)", "test (os=macos)"]
        );
        assert_eq!(
            facts(&w),
            Facts {
                jobs_per_push: 5,
                longest_chain: 3,
                path_filtered: 1,
                scheduled: 1
            }
        );
    }

    #[test]
    fn paths_and_branches_leave_jobs_out() {
        let w = parse(SAMPLE).workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: Some(vec!["README.md".into()]),
            },
        );
        assert_eq!(
            level_ids(&p),
            vec![
                vec!["fmt", "clippy"],
                vec!["test (os=linux)", "test (os=macos)"]
            ]
        );
        assert_eq!(p.skipped[0].job, "build-bit");
        assert!(p.skipped[0].reason.contains("crates/bit/**"));
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: Some(vec!["crates/bit/src/main.rs".into()]),
            },
        );
        assert_eq!(p.levels.len(), 3);

        let w = parse("a: echo\nb:\n  branches: [main, release/*]\n  run: echo\n").workflow;
        let on = |branch: &str| {
            plan(
                &w,
                &Trigger::Push {
                    branch: branch.into(),
                    changed: None,
                },
            )
            .instances()
            .map(|i| i.id.clone())
            .collect::<Vec<_>>()
        };
        assert_eq!(on("main"), ["a", "b"]);
        assert_eq!(on("release/2"), ["a", "b"]);
        assert_eq!(on("feature"), ["a"]);
    }

    #[test]
    fn a_cycle_is_reported_on_the_first_job_in_it() {
        let w = parse("a: echo\nb:\n  needs: [c]\n  run: echo\nc:\n  needs: [b]\n  run: echo\n")
            .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["a"]]);
        assert_eq!(p.problems.len(), 1);
        assert_eq!(p.problems[0].line, 2);
        assert_eq!(
            p.problems[0].message,
            "These jobs need each other, so none can start: b, c."
        );
    }

    #[test]
    fn running_named_jobs_brings_what_they_need() {
        let w = parse(SAMPLE).workflow;
        let p = plan(
            &w,
            &Trigger::Manual {
                jobs: vec!["test".into()],
                branch: "x".into(),
            },
        );
        assert_eq!(
            level_ids(&p),
            vec![vec!["fmt"], vec!["test (os=linux)", "test (os=macos)"]]
        );
        let p = plan(
            &w,
            &Trigger::Schedule {
                job: "nightly".into(),
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["nightly"]]);
    }

    #[test]
    fn matrices_multiply_in_the_order_written() {
        let w = parse(
            "t:\n  matrix:\n    os: [linux, macos]\n    rust: [stable, nightly]\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert_eq!(
            level_ids(&p),
            vec![vec![
                "t (os=linux, rust=stable)",
                "t (os=linux, rust=nightly)",
                "t (os=macos, rust=stable)",
                "t (os=macos, rust=nightly)"
            ]]
        );
    }

    #[test]
    fn conditions_decide() {
        let w = parse("a:\n  if: branch == 'main' && event == 'push'\n  run: echo\nb:\n  if: branch == \n  run: echo\n").workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "dev".into(),
                changed: None,
            },
        );
        assert!(p.instances().next().is_none());
        assert!(p.skipped.iter().any(|s| s.job == "a"));
        assert_eq!(p.problems.len(), 1);
        assert_eq!(p.problems[0].line, 4);
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["a"]]);
    }

    /// HAL-1737: a change request runs what a push to its head branch would, judged against its
    /// whole change: a job kept to `branches: [main]` stays out, `paths` look at every file the
    /// request touches, and conditions see `event == 'change_request'`.
    #[test]
    fn a_change_request_runs_what_its_head_branch_would_against_its_whole_change() {
        let w = parse(
            "lint: echo\n\
             docs:\n  paths: [docs/**]\n  run: echo\n\
             deploy:\n  branches: [main]\n  run: echo\n\
             only-requests:\n  if: event == 'change_request'\n  run: echo\n\
             nightly:\n  on: schedule 0 3 * * *\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::ChangeRequest {
                branch: "feature".into(),
                changed: Some(vec!["src/a.rs".into(), "docs/guide.md".into()]),
            },
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        let ran: Vec<&str> = p.instances().map(|i| i.id.as_str()).collect();
        assert_eq!(ran, ["lint", "docs", "only-requests"]);
        let skipped: Vec<&str> = p.skipped.iter().map(|s| s.job.as_str()).collect();
        assert_eq!(skipped, ["deploy"]);
        // The same file list on a push: the request-only job is left out.
        let push = plan(
            &w,
            &Trigger::Push {
                branch: "feature".into(),
                changed: Some(vec!["src/a.rs".into()]),
            },
        );
        let ran: Vec<&str> = push.instances().map(|i| i.id.as_str()).collect();
        assert_eq!(ran, ["lint"]);
    }

    #[test]
    fn a_matrix_past_the_cap_is_an_error_and_is_not_expanded() {
        // 17 * 16 = 272, past MAX_MATRIX (256).
        let axes: String = (0..17)
            .map(|i| format!("v{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let other: String = (0..16)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let text = format!("t:\n  matrix:\n    a: [{axes}]\n    b: [{other}]\n  run: echo\n");
        let w = parse(&text).workflow;
        assert!(w.jobs["t"].matrix_size() > MAX_MATRIX);
        assert!(expand(&w.jobs["t"]).is_empty());
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert_eq!(p.problems.len(), 1, "{:?}", p.problems);
        assert!(
            p.problems[0].message.contains("more than the 256 allowed"),
            "{}",
            p.problems[0].message
        );
        assert!(p.instances().next().is_none());
    }

    #[test]
    fn a_matrix_at_the_cap_still_plans() {
        let values: String = (0..MAX_MATRIX)
            .map(|i| format!("v{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let w = parse(&format!("t:\n  matrix:\n    n: [{values}]\n  run: echo\n")).workflow;
        assert_eq!(matrix_len(&w.jobs["t"]), Ok(MAX_MATRIX));
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.instances().count(), MAX_MATRIX);
    }

    #[test]
    fn a_need_left_out_by_a_filter_is_not_waited_for() {
        let w = parse(
            "lint:\n  branches: [main]\n  run: echo\n\
             test:\n  needs: [lint]\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "feature".into(),
                changed: None,
            },
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(level_ids(&p), vec![vec!["test"]]);
        assert!(p.levels[0][0].needs.is_empty());
        assert_eq!(p.skipped[0].job, "lint");
    }

    #[test]
    fn a_self_cycle_of_three_is_reported_and_unrelated_jobs_still_plan() {
        let w = parse(
            "ok: echo\n\
             a:\n  needs: [b]\n  run: echo\n\
             b:\n  needs: [c]\n  run: echo\n\
             c:\n  needs: [a]\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["ok"]]);
        assert_eq!(p.problems.len(), 1);
        assert!(p.problems[0].message.contains("a, b, c") || p.problems[0].message.contains("a"));
    }

    #[test]
    fn a_manual_run_ignores_path_and_branch_filters() {
        let w = parse("deploy:\n  branches: [main]\n  paths: [deploy/**]\n  run: echo\n").workflow;
        let p = plan(
            &w,
            &Trigger::Manual {
                jobs: vec!["deploy".into()],
                branch: "feature".into(),
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["deploy"]]);
        assert!(p.skipped.is_empty());
    }

    #[test]
    fn schedule_trigger_does_not_run_push_jobs() {
        let w = parse(SAMPLE).workflow;
        let p = plan(
            &w,
            &Trigger::Schedule {
                job: "nightly".into(),
            },
        );
        let ids: Vec<&str> = p.instances().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["nightly"]);
        assert!(!ids.contains(&"fmt"));
    }

    #[test]
    fn a_false_condition_skips_the_job_and_its_dependents_do_not_wait() {
        let w = parse(
            "gate:\n  if: branch == 'main'\n  run: echo\n\
             after:\n  needs: [gate]\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "dev".into(),
                changed: None,
            },
        );
        assert_eq!(level_ids(&p), vec![vec!["after"]]);
        assert!(p.skipped.iter().any(|s| s.job == "gate"));
    }

    #[test]
    fn empty_changed_list_skips_path_filtered_jobs() {
        let w = parse("docs:\n  paths: [docs/**]\n  run: echo\nlint: echo\n").workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: Some(vec![]),
            },
        );
        let ids: Vec<&str> = p.instances().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["lint"]);
        assert_eq!(p.skipped[0].job, "docs");
    }
}
