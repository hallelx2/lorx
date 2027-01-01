//! A repository's workflows (HAL-1621): every `.lorx/actions/*.yml` is one, named after its file
//! (`ci`, `nightly`, `deploy`), leaving the rest of `.lorx/` for Lorx's other configuration. The
//! old place, `.lorx/ci.yml`, still counts as `ci` (with a warning) unless `.lorx/actions/ci.yml`
//! exists.
//!
//! The files are read together, and can be planned as one: a job is then `workflow:job` (just
//! `job` when there is one workflow), so the same step in several workflows is one step to the
//! cache, and runs once.

use indexmap::IndexMap;
use serde::Serialize;

use crate::workflow::{Parsed, Problem, Severity, Workflow, parse};

/// Where workflows live.
pub const DIR: &str = ".lorx/actions";
/// Where the one workflow used to live.
pub const LEGACY: &str = ".lorx/ci.yml";

/// Separates a workflow from a job in a combined plan: `nightly:test`.
pub const SEP: char = ':';

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Named {
    /// `ci`, from `.lorx/actions/ci.yml`.
    pub name: String,
    /// The file, from the repository's root.
    pub path: String,
    pub parsed: Parsed,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Set {
    /// In name order.
    pub workflows: Vec<Named>,
}

/// Whether `path` (from the root) is a workflow file, and its name.
pub fn workflow_name(path: &str) -> Option<String> {
    if path == LEGACY {
        return Some("ci".to_owned());
    }
    let file = path.strip_prefix(DIR)?.strip_prefix('/')?;
    if file.contains('/') {
        return None;
    }
    let stem = file
        .strip_suffix(".yml")
        .or_else(|| file.strip_suffix(".yaml"))?;
    let ok = !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| stem.to_owned())
}

impl Set {
    /// Reads workflow files: `(path from the root, text)`, in any order. Paths that are not
    /// workflow files are ignored.
    pub fn read(files: impl IntoIterator<Item = (String, String)>) -> Set {
        let mut by_name: IndexMap<String, Named> = IndexMap::new();
        let mut legacy: Option<Named> = None;
        for (path, text) in files {
            let Some(name) = workflow_name(&path) else {
                continue;
            };
            let named = Named {
                name: name.clone(),
                parsed: parse(&text),
                path: path.clone(),
            };
            if path == LEGACY {
                legacy = Some(named);
            } else if let Some(other) = by_name.get(&name) {
                // `ci.yml` and `ci.yaml` both: keep the .yml one, and say so rather than let a
                // listing's order decide.
                let (keep, drop) = if other.path.ends_with(".yml") {
                    (other.clone(), named)
                } else {
                    (named, other.clone())
                };
                let mut keep = keep;
                keep.parsed.problems.insert(
                    0,
                    Problem {
                        severity: Severity::Error,
                        line: 1,
                        column: 1,
                        message: format!(
                            "{} and {} are both the workflow “{name}”: remove one.",
                            keep.path, drop.path
                        ),
                    },
                );
                by_name.insert(name, keep);
            } else {
                by_name.insert(name, named);
            }
        }
        if let Some(mut old) = legacy
            && !by_name.contains_key("ci")
        {
            old.parsed.problems.insert(
                0,
                Problem {
                    severity: Severity::Warning,
                    line: 1,
                    column: 1,
                    message: format!(
                        "Workflows live in {DIR}/ now: move this file to {DIR}/ci.yml (it still runs from here meanwhile)."
                    ),
                },
            );
            by_name.insert("ci".to_owned(), old);
        }
        let mut workflows: Vec<Named> = by_name.into_values().collect();
        workflows.sort_by(|a, b| a.name.cmp(&b.name));
        Set { workflows }
    }

    pub fn is_empty(&self) -> bool {
        self.workflows.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Named> {
        self.workflows.iter().find(|w| w.name == name)
    }

    /// One file, as a workflow named `name` whatever its place (`bit run --file`).
    pub fn single(name: &str, path: &str, text: &str) -> Set {
        Set {
            workflows: vec![Named {
                name: name.to_owned(),
                path: path.to_owned(),
                parsed: parse(text),
            }],
        }
    }

    /// Whether any file has an error.
    pub fn is_valid(&self) -> bool {
        self.workflows.iter().all(|w| w.parsed.is_valid())
    }

    /// The one workflow's name, when there is exactly one.
    pub fn only_name(&self) -> Option<&str> {
        match self.workflows.as_slice() {
            [only] => Some(only.name.as_str()),
            _ => None,
        }
    }

    /// Every workflow as one: jobs named `workflow:job` (just `job` when there is only one
    /// workflow), each workflow's `needs` pointing at its own jobs.
    pub fn combined(&self) -> Workflow {
        if let [only] = self.workflows.as_slice() {
            return only.parsed.workflow.clone();
        }
        let mut out = Workflow {
            cancel_in_progress: true,
            ..Workflow::default()
        };
        for w in &self.workflows {
            if !w.parsed.workflow.cancel_in_progress {
                out.cancel_in_progress = false;
            }
            for (name, job) in &w.parsed.workflow.jobs {
                let mut j = job.clone();
                j.name = qualify(&w.name, name);
                for (n, _) in &mut j.needs {
                    *n = qualify(&w.name, n);
                }
                out.jobs.insert(j.name.clone(), j);
            }
        }
        out
    }

    /// Resolves what someone typed to a job in [`Set::combined`]: `workflow:job`, or a bare
    /// `job` when exactly one workflow has it.
    pub fn resolve(&self, asked: &str) -> Result<String, String> {
        let single = self.workflows.len() == 1;
        if let Some((wf, job)) = asked.split_once(SEP) {
            let w = self
                .get(wf)
                .ok_or_else(|| format!("there is no workflow “{wf}”"))?;
            if !w.parsed.workflow.jobs.contains_key(job) {
                return Err(format!("there is no job “{job}” in {}", w.path));
            }
            return Ok(if single {
                job.to_owned()
            } else {
                asked.to_owned()
            });
        }
        let having: Vec<&Named> = self
            .workflows
            .iter()
            .filter(|w| w.parsed.workflow.jobs.contains_key(asked))
            .collect();
        match having.as_slice() {
            [] => Err(format!("there is no job “{asked}” in any workflow")),
            [w] if single => {
                let _ = w;
                Ok(asked.to_owned())
            }
            [w] => Ok(qualify(&w.name, asked)),
            many => Err(format!(
                "“{asked}” is a job in {}: say which, like {}{SEP}{asked}",
                many.iter()
                    .map(|w| w.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" and "),
                many[0].name
            )),
        }
    }
}

fn qualify(workflow: &str, job: &str) -> String {
    format!("{workflow}{SEP}{job}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Trigger, plan};

    fn files(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect()
    }

    #[test]
    fn files_are_named_after_themselves() {
        assert_eq!(workflow_name(".lorx/actions/ci.yml").as_deref(), Some("ci"));
        assert_eq!(
            workflow_name(".lorx/actions/nightly.yaml").as_deref(),
            Some("nightly")
        );
        assert_eq!(workflow_name(".lorx/ci.yml").as_deref(), Some("ci"));
        assert_eq!(workflow_name(".lorx/actions/sub/x.yml"), None);
        assert_eq!(workflow_name(".lorx/actions/notes.md"), None);
        assert_eq!(workflow_name(".lorx/review.yml"), None);
        assert_eq!(workflow_name(".lorx/actions/bad name.yml"), None);
    }

    #[test]
    fn the_old_place_counts_until_the_new_one_exists() {
        let s = Set::read(files(&[(".lorx/ci.yml", "a: echo\n")]));
        assert_eq!(s.workflows.len(), 1);
        let w = &s.workflows[0];
        assert_eq!((w.name.as_str(), w.path.as_str()), ("ci", ".lorx/ci.yml"));
        assert_eq!(w.parsed.problems[0].severity, Severity::Warning);
        assert!(
            w.parsed.problems[0]
                .message
                .contains(".lorx/actions/ci.yml")
        );

        let s = Set::read(files(&[
            (".lorx/ci.yml", "old: echo\n"),
            (".lorx/actions/ci.yml", "new: echo\n"),
        ]));
        assert_eq!(s.workflows.len(), 1);
        assert!(s.workflows[0].parsed.workflow.jobs.contains_key("new"));
    }

    #[test]
    fn several_workflows_plan_as_one() {
        let s = Set::read(files(&[
            (
                ".lorx/actions/nightly.yml",
                "test:\n  on: schedule 0 3 * * *\n  run: cargo test\n",
            ),
            (
                ".lorx/actions/ci.yml",
                "lint: cargo fmt --check\ntest:\n  needs: [lint]\n  run: cargo test\n",
            ),
        ]));
        assert_eq!(
            s.workflows
                .iter()
                .map(|w| w.name.as_str())
                .collect::<Vec<_>>(),
            ["ci", "nightly"]
        );
        let w = s.combined();
        assert_eq!(
            w.jobs.keys().collect::<Vec<_>>(),
            ["ci:lint", "ci:test", "nightly:test"]
        );
        assert_eq!(w.jobs["ci:test"].needs[0].0, "ci:lint");
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        let ids: Vec<Vec<&str>> = p
            .levels
            .iter()
            .map(|l| l.iter().map(|i| i.id.as_str()).collect())
            .collect();
        assert_eq!(ids, vec![vec!["ci:lint"], vec!["ci:test"]]);
        assert_eq!(p.scheduled[0].0, "nightly:test");

        assert_eq!(s.resolve("lint"), Ok("ci:lint".into()));
        assert_eq!(s.resolve("nightly:test"), Ok("nightly:test".into()));
        assert!(s.resolve("test").unwrap_err().contains("ci and nightly"));
        assert!(s.resolve("nope").is_err());
        assert!(s.resolve("other:lint").is_err());
    }

    #[test]
    fn yml_and_yaml_of_one_name_are_an_error_not_a_coin_toss() {
        for order in [
            [".lorx/actions/ci.yml", ".lorx/actions/ci.yaml"],
            [".lorx/actions/ci.yaml", ".lorx/actions/ci.yml"],
        ] {
            let s = Set::read(
                order
                    .iter()
                    .map(|p| (p.to_string(), "a: echo\n".to_string())),
            );
            assert_eq!(s.workflows.len(), 1);
            assert_eq!(s.workflows[0].path, ".lorx/actions/ci.yml");
            assert!(!s.is_valid());
            assert!(
                s.workflows[0].parsed.problems[0]
                    .message
                    .contains("are both the workflow “ci”")
            );
        }
    }

    #[test]
    fn one_workflow_keeps_plain_names() {
        let s = Set::read(files(&[(".lorx/actions/ci.yml", "lint: echo\n")]));
        assert_eq!(s.combined().jobs.keys().collect::<Vec<_>>(), ["lint"]);
        assert_eq!(s.resolve("ci:lint"), Ok("lint".into()));
        assert_eq!(s.resolve("lint"), Ok("lint".into()));
    }

    #[test]
    fn ignored_paths_and_empty_sets() {
        let s = Set::read(files(&[
            (".lorx/review.yml", "a: echo\n"),
            (".lorx/actions/sub/x.yml", "a: echo\n"),
            (".lorx/actions/notes.md", "a: echo\n"),
            (".lorx/actions/bad name.yml", "a: echo\n"),
        ]));
        assert!(s.is_empty());
        assert!(s.only_name().is_none());
        assert!(Set::default().is_empty());
    }

    #[test]
    fn single_keeps_the_given_name_and_path() {
        let s = Set::single("local", "ci.local.yml", "a: echo\n");
        assert_eq!(s.only_name(), Some("local"));
        assert_eq!(s.get("local").unwrap().path, "ci.local.yml");
        assert!(s.is_valid());
        assert_eq!(s.combined().jobs.keys().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn resolve_errors_name_the_missing_workflow_or_job() {
        let s = Set::read(files(&[
            (".lorx/actions/ci.yml", "lint: echo\n"),
            (".lorx/actions/docs.yml", "build: echo\n"),
        ]));
        assert!(s.resolve("ci:nope").unwrap_err().contains("no job"));
        assert!(s.resolve("other:lint").unwrap_err().contains("no workflow"));
        assert_eq!(s.resolve("docs:build"), Ok("docs:build".into()));
        assert!(s.resolve("missing").is_err());
    }

    #[test]
    fn a_parse_error_in_one_file_makes_the_set_invalid() {
        let s = Set::read(files(&[
            (".lorx/actions/ci.yml", "a: echo\n"),
            (
                ".lorx/actions/bad.yml",
                "a:\n  needs: [nope]\n  run: echo\n",
            ),
        ]));
        assert!(!s.is_valid());
        assert!(s.get("ci").unwrap().parsed.is_valid());
        assert!(!s.get("bad").unwrap().parsed.is_valid());
    }

    #[test]
    fn yaml_extension_is_accepted() {
        assert_eq!(
            workflow_name(".lorx/actions/nightly.yaml").as_deref(),
            Some("nightly")
        );
        let s = Set::read(files(&[(".lorx/actions/ci.yaml", "a: echo\n")]));
        assert_eq!(s.workflows[0].path, ".lorx/actions/ci.yaml");
    }
}
