//! `bit run` and `bit ci check` (HAL-1505, HAL-1621): the workflows in `.lorx/actions/` planned
//! together and run on this machine by the same engine the server uses (`lorx-actions`), each
//! step skipped when its inputs have passed before, and a step shared by several jobs run once.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
};

use anyhow::{Context, Result, anyhow, bail};
use lorx_actions::{
    Plan, Severity, Trigger, Workflow,
    cache::{Store, files_digest},
    local::{
        Event, JobOutcome, LocalRunner, Report, StepOutcome, container_tool, is_cached, step_keys,
    },
    workflows::{self, Set},
};

use crate::ui::{self, Style};

/// Ctrl-C or SIGTERM: the first asks the engine to stop running steps (their process groups
/// included); a second kills those groups and ends the process, in case a step ignored the first.
fn watch_stop(cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<()> {
    #[cfg(unix)]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // An iterator delivers every signal, so a second press is not coalesced into the first.
        let mut signals = signal_hook::iterator::Signals::new([
            signal_hook::consts::SIGINT,
            signal_hook::consts::SIGTERM,
        ])
        .context("could not install the stop-signal handler")?;
        let presses = std::sync::Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for _sig in signals.forever() {
                let n = presses.fetch_add(1, Ordering::Relaxed) + 1;
                cancel.store(true, Ordering::Relaxed);
                if n == 1 {
                    eprintln!(
                        "Stopping: waiting for running steps to end (Ctrl-C again to stop now)."
                    );
                } else {
                    lorx_actions::local::kill_running_steps();
                    std::process::exit(130);
                }
            }
        });
    }
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let presses = std::sync::Arc::new(AtomicUsize::new(0));
        ctrlc::set_handler(move || {
            let n = presses.fetch_add(1, Ordering::Relaxed) + 1;
            cancel.store(true, Ordering::Relaxed);
            if n == 1 {
                eprintln!("Stopping: waiting for running steps to end (Ctrl-C again to stop now).");
            } else {
                lorx_actions::local::kill_running_steps();
                std::process::exit(130);
            }
        })
        .context("could not install the Ctrl-C handler")?;
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = cancel;
    }
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The checkout this runs in.
fn root() -> Result<PathBuf> {
    // Finding the checkout takes git: say so plainly when there is none.
    crate::setup::git()?;
    let here = std::env::current_dir()?;
    git(&here, &["rev-parse", "--show-toplevel"])
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("not in a git checkout: run this inside one"))
}

/// The workflows: every `.lorx/actions/*.yml` (and the old `.lorx/ci.yml`), or just `file`;
/// only `workflow` when one is named.
fn load(root: &Path, file: Option<&Path>, workflow: Option<&str>) -> Result<Set> {
    let mut files: Vec<(String, String)> = Vec::new();
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| anyhow!("reading {}: {e}", path.display()))
    };
    match file {
        Some(f) => {
            let full = if f.is_absolute() {
                f.to_owned()
            } else {
                std::env::current_dir()?.join(f)
            };
            let name = full
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| anyhow!("{} is not a file", full.display()))?;
            // Named after itself, and reported against the file given, wherever it is.
            return Ok(Set::single(
                name,
                &full.display().to_string(),
                &read(&full)?,
            ));
        }
        None => {
            let dir = root.join(workflows::DIR);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let rel = format!("{}/{}", workflows::DIR, e.file_name().to_string_lossy());
                    if workflows::workflow_name(&rel).is_some() && e.path().is_file() {
                        files.push((rel, read(&e.path())?));
                    }
                }
            }
            let legacy = root.join(workflows::LEGACY);
            if legacy.is_file() {
                files.push((workflows::LEGACY.to_owned(), read(&legacy)?));
            }
        }
    }
    let mut set = Set::read(files);
    if set.is_empty() {
        bail!(
            "there are no workflows here: write one in {}/ci.yml (top-level keys are jobs; a bare string is a run)",
            workflows::DIR
        );
    }
    if let Some(name) = workflow {
        let known: Vec<String> = set.workflows.iter().map(|w| w.name.clone()).collect();
        set.workflows.retain(|w| w.name == name);
        if set.is_empty() {
            bail!(
                "there is no workflow “{name}” (there are: {})",
                known.join(", ")
            );
        }
    }
    Ok(set)
}

/// Each workflow's problems, as compilers print them (`file:line:column: error: ...`), so
/// editors and terminals can jump to them: what is wrong in the file, and (with `plans`) what
/// its plan finds (a cycle), each against its own file.
fn print_problems(root: &Path, set: &Set, plans: bool, style: Style) {
    for w in &set.workflows {
        let shown = display_path(&root.join(&w.path));
        for p in workflow_problems(w, plans) {
            let kind = match p.severity {
                Severity::Error => style.red("error"),
                Severity::Warning => style.yellow("warning"),
            };
            eprintln!("{shown}:{}:{}: {kind}: {}", p.line, p.column, p.message);
        }
    }
}

/// A workflow's problems, and with `plans` the ones planning it finds (a cycle), which are
/// the same on every trigger.
fn workflow_problems(w: &workflows::Named, plans: bool) -> Vec<lorx_actions::Problem> {
    let mut out = w.parsed.problems.clone();
    if plans {
        let p = lorx_actions::plan(
            &w.parsed.workflow,
            &Trigger::Push {
                branch: String::new(),
                changed: None,
            },
        );
        out.extend(p.problems);
    }
    out
}

fn display_path(path: &Path) -> String {
    std::env::current_dir()
        .ok()
        .and_then(|d| path.strip_prefix(&d).ok().map(Path::to_owned))
        .unwrap_or_else(|| path.to_owned())
        .display()
        .to_string()
}

/// The branch checked out ("HEAD" when detached).
fn branch(root: &Path) -> String {
    git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|| "HEAD".into())
}

/// What a push from here would change: the files that differ from where this branch left the
/// remote's default branch, committed or not, and new files. `None` when there is no remote
/// default branch to compare with (then everything counts as changed).
fn changed_files(root: &Path) -> Option<Vec<String>> {
    let upstream = git(root, &["rev-parse", "--abbrev-ref", "origin/HEAD"]).or_else(|| {
        ["origin/main", "origin/master"]
            .into_iter()
            .find(|r| git(root, &["rev-parse", "--verify", "-q", r]).is_some())
            .map(str::to_owned)
    })?;
    let base = git(root, &["merge-base", "HEAD", &upstream])?;
    let mut files: Vec<String> = git(root, &["diff", "--name-only", &base])?
        .lines()
        .map(str::to_owned)
        .collect();
    if let Some(new) = git(root, &["ls-files", "--others", "--exclude-standard"]) {
        files.extend(new.lines().map(str::to_owned));
    }
    files.sort();
    files.dedup();
    Some(files)
}

fn store() -> Option<Store> {
    dirs::cache_dir().map(|d| Store::new(d.join("lorx").join("steps")))
}

pub struct CheckOptions {
    pub file: Option<PathBuf>,
    pub json: bool,
}

/// `bit ci check`: every workflow's problems, and the plan a push would make, without running
/// anything.
pub fn check(opts: CheckOptions) -> Result<()> {
    let root = root()?;
    let set = load(&root, opts.file.as_deref(), None)?;
    let combined = set.combined();
    let facts = lorx_actions::facts(&combined);
    let plan = lorx_actions::plan(
        &combined,
        &Trigger::Push {
            branch: branch(&root),
            changed: None,
        },
    );
    let file_problems: Vec<(String, lorx_actions::Problem)> = set
        .workflows
        .iter()
        .flat_map(|w| {
            workflow_problems(w, true)
                .into_iter()
                .map(move |p| (w.path.clone(), p))
        })
        .collect();
    let errors = file_problems
        .iter()
        .filter(|(_, p)| p.severity == Severity::Error)
        .count();
    let warnings = file_problems.len() - errors;
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "workflows": set.workflows.iter().map(|w| serde_json::json!({ "name": w.name, "file": w.path, "jobs": w.parsed.workflow.jobs.len() })).collect::<Vec<_>>(),
                "valid": errors == 0,
                "problems": file_problems.iter().map(|(f, p)| serde_json::json!({ "file": f, "severity": p.severity, "line": p.line, "column": p.column, "message": p.message })).collect::<Vec<_>>(),
                "facts": facts,
                "levels": plan.levels.iter().map(|l| l.iter().map(|i| &i.id).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "scheduled": plan.scheduled,
            }))?
        );
    } else {
        let style = Style {
            on: ui::use_color("auto"),
        };
        print_problems(&root, &set, true, style);
        let extra = if warnings > 0 {
            format!(
                " · {warnings} warning{}",
                if warnings == 1 { "" } else { "s" }
            )
        } else {
            String::new()
        };
        if errors > 0 {
            println!(
                "{}{extra}",
                style.red(&format!(
                    "{errors} error{}",
                    if errors == 1 { "" } else { "s" }
                ))
            );
        } else {
            let names: Vec<&str> = set.workflows.iter().map(|w| w.name.as_str()).collect();
            println!(
                "{}{extra} · {} ({}) · {} jobs in {} levels · {} per push · {} path-filtered · {} scheduled",
                style.green("Valid"),
                if names.len() == 1 {
                    "1 workflow".to_owned()
                } else {
                    format!("{} workflows", names.len())
                },
                names.join(", "),
                combined.jobs.len(),
                facts.longest_chain,
                facts.jobs_per_push,
                facts.path_filtered,
                facts.scheduled
            );
        }
    }
    if errors > 0 {
        return Err(crate::Exit(1).into());
    }
    Ok(())
}

pub struct RunOptions {
    pub jobs: Vec<String>,
    pub all: bool,
    pub no_cache: bool,
    pub list: bool,
    pub json: bool,
    pub file: Option<PathBuf>,
    /// Only this workflow.
    pub workflow: Option<String>,
}

/// `bit run`: plans every workflow as a push from here would (or the jobs named, with what they
/// need) and runs them together, skipping steps that already passed and running a step shared
/// by several jobs once.
pub fn run(opts: RunOptions) -> Result<()> {
    let root = root()?;
    let set = load(&root, opts.file.as_deref(), opts.workflow.as_deref())?;
    let style = Style {
        on: !opts.json && ui::use_color("auto"),
    };
    let branch = branch(&root);
    if !set.is_valid() {
        print_problems(&root, &set, false, style);
        bail!("the workflows have errors: fix them first (bit ci check lists them)");
    }
    let combined = set.combined();
    let jobs: Vec<String> = opts
        .jobs
        .iter()
        .map(|j| set.resolve(j).map_err(|e| anyhow!("{e}")))
        .collect::<Result<_>>()?;
    let trigger = if !jobs.is_empty() {
        Trigger::Manual {
            jobs,
            branch: branch.clone(),
        }
    } else {
        Trigger::Push {
            branch: branch.clone(),
            changed: if opts.all { None } else { changed_files(&root) },
        }
    };
    let plan = lorx_actions::plan(&combined, &trigger);
    if plan.problems.iter().any(|p| p.severity == Severity::Error) {
        print_problems(&root, &set, true, style);
        bail!("the jobs cannot be planned");
    }
    // Warnings are worth seeing, never worth stopping for.
    print_problems(&root, &set, false, style);
    let store = store();

    if opts.list {
        return list(
            &root,
            &combined,
            set.only_name(),
            &plan,
            store.as_ref(),
            opts.json,
            style,
        );
    }
    if plan.levels.is_empty() {
        if opts.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({ "plan": plan, "report": null }))?
            );
        } else {
            println!("Nothing to run.");
            for s in &plan.skipped {
                println!("  {} {} ({})", style.dim("skipped"), s.job, s.reason);
            }
        }
        return Ok(());
    }
    // The secrets the workflows name (HAL-2345): from the environment, else .lorx/secrets.env.
    // Every job's, not only the planned ones': a step is given only its own job's, and the rest
    // are taken out of its environment and masked in what it prints.
    let names: std::collections::BTreeSet<String> = combined
        .jobs
        .values()
        .flat_map(|j| j.secrets.iter().cloned())
        .collect();
    let mut found = crate::ci_secrets::find(&root, &names, |n| std::env::var(n).ok())?;
    let planned: std::collections::BTreeSet<&String> = plan
        .instances()
        .filter_map(|i| combined.jobs.get(&i.job))
        .flat_map(|j| j.secrets.iter())
        .collect();
    found.missing.retain(|n| planned.contains(n));
    let short: Vec<&str> = found
        .values
        .iter()
        .filter(|(_, v)| v.chars().count() < crate::ci_secrets::MIN_MASKED)
        .map(|(n, _)| n.as_str())
        .collect();
    if !short.is_empty() && !opts.json {
        eprintln!(
            "{} {} under {} characters, so not masked in the output: {}",
            style.yellow("!"),
            if short.len() == 1 {
                "a secret is"
            } else {
                "secrets are"
            },
            crate::ci_secrets::MIN_MASKED,
            short.join(", ")
        );
    }
    if !found.missing.is_empty() && !opts.json {
        eprintln!(
            "{} not in the environment or {}: {} (the jobs that need {} will fail)",
            style.red("✗"),
            crate::ci_secrets::FILE,
            found.missing.join(", "),
            if found.missing.len() == 1 {
                "it"
            } else {
                "them"
            }
        );
    }
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    watch_stop(cancel.clone())?;
    let runner = LocalRunner {
        root: root.clone(),
        cache: store,
        reuse: !opts.no_cache,
        container: container_tool(),
        cancel: Some(cancel),
        workflow: set.only_name().map(str::to_owned),
        cache_scope: None,
        // Only the ones a planned job names; a job whose secret was found nowhere fails, naming it.
        secrets: found.values,
    };
    let (tx, rx) = mpsc::channel();
    let report = std::thread::scope(|s| {
        let handle = s.spawn(|| {
            let r = runner.run(&combined, &plan, &tx);
            drop(tx);
            r
        });
        let width = plan.instances().map(|i| ui::cols(&i.id)).max().unwrap_or(0);
        for ev in rx {
            if opts.json {
                continue;
            }
            print_event(&ev, width, style);
        }
        handle.join().expect("the runner never panics")
    });
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "plan": plan, "report": report }))?
        );
    } else {
        summary(&plan, &report, style);
    }
    if !report.passed {
        return Err(crate::Exit(1).into());
    }
    Ok(())
}

fn print_event(ev: &Event, width: usize, style: Style) {
    let tag = |id: &str| style.cyan(&ui::pad(id, width));
    match ev {
        Event::JobStarted { .. } => {}
        Event::StepStarted { id, step } => {
            eprintln!("{} {} {}", tag(id), style.dim("▶"), style.bold(step))
        }
        Event::StepCached { id, step, inputs } => eprintln!(
            "{} {} {step} {}",
            tag(id),
            style.green("✓"),
            style.dim(&if inputs.is_empty() {
                "(cached: these inputs passed before)".to_owned()
            } else {
                format!(
                    "(cached: these inputs passed before, with {})",
                    inputs.join(", ")
                )
            })
        ),
        Event::Line { id, line } => {
            eprintln!("{} {} {}", tag(id), style.dim("│"), ui::clean_line(line))
        }
        Event::JobFinished { .. } => {}
        Event::Stopping { failed, fail_fast } => {
            let them = if failed.len() == 1 { "it" } else { "them" };
            eprintln!(
                "{} {} failed: {}",
                style.red("✗"),
                failed.join(", "),
                if *fail_fast {
                    // HAL-2145: the first failure ends the run, running jobs included.
                    "the rest of the run stops (fail_fast: false keeps it going)".to_owned()
                } else {
                    format!("the jobs that need {them} will not run")
                }
            )
        }
    }
}

fn seconds(s: f64) -> String {
    if s < 60.0 {
        format!("{s:.1}s")
    } else {
        format!("{}m{:02}s", (s / 60.0) as u64, (s % 60.0) as u64)
    }
}

fn summary(plan: &Plan, report: &Report, style: Style) {
    println!();
    for j in &report.jobs {
        let (mark, word) = match j.outcome {
            JobOutcome::Passed => (style.green("✓"), style.green("passed")),
            JobOutcome::Cached => (style.green("✓"), style.dim("cached")),
            JobOutcome::Failed => (style.red("✗"), style.red("failed")),
            JobOutcome::NotRun => (style.dim("·"), style.dim("not run")),
            JobOutcome::Cancelled => (style.yellow("■"), style.yellow("cancelled")),
        };
        let cached = j
            .steps
            .iter()
            .filter(|s| s.outcome == StepOutcome::Cached)
            .count();
        let note = match (&j.error, j.outcome) {
            (Some(e), _) => format!(" {}", style.red(e)),
            (None, JobOutcome::Passed) if cached > 0 => {
                style.dim(&format!(" ({cached} of {} steps cached)", j.steps.len()))
            }
            _ => String::new(),
        };
        let failed_step = j
            .steps
            .iter()
            .find(|s| {
                matches!(
                    s.outcome,
                    StepOutcome::Failed { .. } | StepOutcome::TimedOut { .. }
                )
            })
            .map(|s| match s.outcome {
                StepOutcome::TimedOut { .. } => format!(" ({} timed out)", s.name),
                StepOutcome::Failed { code: Some(c), .. } => format!(" ({} exited {c})", s.name),
                _ => format!(" ({} failed)", s.name),
            })
            .unwrap_or_default();
        println!(
            "{mark} {} {word} {}{failed_step}{note}",
            j.id,
            style.dim(&seconds(j.seconds))
        );
    }
    for s in &plan.skipped {
        println!(
            "{} {} {} ({})",
            style.dim("·"),
            s.job,
            style.dim("skipped"),
            s.reason
        );
    }
    let failed = report
        .jobs
        .iter()
        .filter(|j| j.outcome == JobOutcome::Failed)
        .count();
    println!(
        "\n{} in {}",
        if report.passed {
            style.green("All passed")
        } else {
            style.red(&format!("{failed} failed"))
        },
        seconds(report.seconds)
    );
}

/// `bit run --list`: the plan, with what the cache would skip.
fn list(
    root: &Path,
    workflow: &Workflow,
    // The workflow's name when there is only one (steps' LORX_WORKFLOW, so their cache keys).
    single: Option<&str>,
    plan: &Plan,
    store: Option<&Store>,
    json: bool,
    style: Style,
) -> Result<()> {
    let mut rows = Vec::new();
    // As a run keys its steps: on the whole checkout, and only when there is a cache.
    let digest = match store {
        Some(_) => files_digest(root, None).context("reading the checkout")?,
        None => String::new(),
    };
    for (n, level) in plan.levels.iter().enumerate() {
        for inst in level {
            let job = &workflow.jobs[&inst.job];
            let keys = step_keys(
                job,
                inst,
                &digest,
                single,
                root,
                container_tool().as_deref(),
            );
            let cached: Vec<bool> = keys
                .iter()
                .map(|k| store.is_some_and(|s| is_cached(s, k)))
                .collect();
            rows.push((n + 1, inst, job, keys, cached));
        }
    }
    if json {
        let out: Vec<_> = rows
            .iter()
            .map(|(level, inst, job, keys, cached)| {
                serde_json::json!({
                    "level": level,
                    "id": inst.id,
                    "needs": inst.needs,
                    "steps": job.steps.iter().zip(keys).zip(cached).map(|((s, k), c)| serde_json::json!({ "name": s.name, "run": s.run, "key": k, "cached": c })).collect::<Vec<_>>(),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "jobs": out, "skipped": plan.skipped, "scheduled": plan.scheduled })
            )?
        );
        return Ok(());
    }
    let mut last = 0;
    for (level, inst, job, _, cached) in &rows {
        if *level != last {
            println!("{}", style.bold(&format!("Level {level}")));
            last = *level;
        }
        let all = cached.iter().all(|c| *c);
        let some = cached.iter().filter(|c| **c).count();
        let note = if all {
            style.green(" (cached: would be skipped)")
        } else if some > 0 {
            style.dim(&format!(" ({some} of {} steps cached)", cached.len()))
        } else {
            String::new()
        };
        let place = job
            .image
            .as_deref()
            .map(|i| style.dim(&format!(" in {i}")))
            .unwrap_or_default();
        println!("  {}{place}{note}", inst.id);
    }
    for s in &plan.skipped {
        println!("{} {} ({})", style.dim("skipped"), s.job, s.reason);
    }
    for (job, cron) in &plan.scheduled {
        println!("{} {job} ({cron})", style.dim("scheduled"));
    }
    Ok(())
}

pub struct GraphOptions {
    pub jobs: Vec<String>,
    pub all: bool,
    pub format: String,
    pub workflow: Option<String>,
}

/// `bit ci graph`: the plan a push from here (or the jobs named) would run, as a graph.
pub fn graph(opts: GraphOptions) -> Result<()> {
    use lorx_actions::graph::{self, NodeState};
    let root = root()?;
    let set = load(&root, None, opts.workflow.as_deref())?;
    let combined = set.combined();
    let jobs: Vec<String> = opts
        .jobs
        .iter()
        .map(|j| set.resolve(j).map_err(|e| anyhow!("{e}")))
        .collect::<Result<_>>()?;
    let branch = branch(&root);
    let trigger = if !jobs.is_empty() {
        Trigger::Manual { jobs, branch }
    } else {
        Trigger::Push {
            branch,
            changed: if opts.all { None } else { changed_files(&root) },
        }
    };
    let plan = lorx_actions::plan(&combined, &trigger);
    // What the cache would do with each instance's steps.
    let store = store();
    let digest = match &store {
        Some(_) => files_digest(&root, None).ok(),
        None => None,
    };
    let container = container_tool();
    let state = |key: &str| -> NodeState {
        let (Some(store), Some(digest)) = (&store, &digest) else {
            return NodeState::Runs;
        };
        let Some(inst) = plan.instances().find(|i| i.id == key) else {
            return NodeState::Runs;
        };
        let keys = step_keys(
            &combined.jobs[&inst.job],
            inst,
            digest,
            set.only_name(),
            &root,
            container.as_deref(),
        );
        let cached = keys.iter().filter(|k| is_cached(store, k)).count();
        match cached {
            0 => NodeState::Runs,
            n if n == keys.len() => NodeState::Cached,
            _ => NodeState::PartlyCached,
        }
    };
    match opts.format.as_str() {
        "dot" => print!("{}", graph::dot(&plan, state)),
        "json" => println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "nodes": plan.instances().map(|i| serde_json::json!({
                    "id": i.id,
                    "job": i.job,
                    "matrix": i.matrix,
                    "level": plan.levels.iter().position(|l| l.iter().any(|x| x.id == i.id)).map(|n| n + 1),
                    "cache": match state(&i.id) { NodeState::Cached => "cached", NodeState::PartlyCached => "partly_cached", NodeState::Runs => "runs" },
                })).collect::<Vec<_>>(),
                "edges": plan.instances().flat_map(|i| i.needs.iter().map(move |n| serde_json::json!({ "from": n, "to": i.id }))).collect::<Vec<_>>(),
                "skipped": plan.skipped,
                "scheduled": plan.scheduled,
                "problems": plan.problems,
            }))?
        ),
        _ => print!("{}", graph::mermaid(&plan, state)),
    }
    Ok(())
}
