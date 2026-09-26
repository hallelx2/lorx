//! `bit run` and `bit ci check` (HAL-1505): `.lorx/ci.yml` planned and run on this machine by
//! the same engine the server uses (`lorx-actions`), each step skipped when its inputs have
//! passed before.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
};

use anyhow::{Context, Result, anyhow, bail};
use lorx_actions::{
    Parsed, Plan, Severity, Trigger,
    cache::{Store, files_digest},
    local::{
        Event, JobOutcome, LocalRunner, Report, StepOutcome, container_tool, is_cached, step_keys,
    },
};

use crate::ui::{self, Style};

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
    let here = std::env::current_dir()?;
    git(&here, &["rev-parse", "--show-toplevel"])
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("not in a git checkout: run this inside one"))
}

fn workflow_file(root: &Path, file: Option<&Path>) -> PathBuf {
    match file {
        Some(f) if f.is_absolute() => f.to_owned(),
        Some(f) => std::env::current_dir()
            .map(|d| d.join(f))
            .unwrap_or_else(|_| f.to_owned()),
        None => root.join(".lorx").join("ci.yml"),
    }
}

fn read(path: &Path) -> Result<(String, Parsed)> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            anyhow!(
                "there is no {}: write your jobs there (top-level keys are jobs; a bare string is a run)",
                path.display()
            )
        } else {
            anyhow!("reading {}: {e}", path.display())
        }
    })?;
    let parsed = lorx_actions::parse(&text);
    Ok((text, parsed))
}

/// The file's problems, as compilers print them (`file:line:column: error: ...`), so editors
/// and terminals can jump to them.
fn print_problems(path: &Path, parsed: &Parsed, plan: Option<&Plan>, style: Style) {
    let shown = display_path(path);
    let all = parsed
        .problems
        .iter()
        .chain(plan.map(|p| p.problems.as_slice()).unwrap_or_default());
    for p in all {
        let kind = match p.severity {
            Severity::Error => style.red("error"),
            Severity::Warning => style.yellow("warning"),
        };
        eprintln!("{shown}:{}:{}: {kind}: {}", p.line, p.column, p.message);
    }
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

/// `bit ci check`: the file's problems and plan, without running anything.
pub fn check(opts: CheckOptions) -> Result<()> {
    let root = root()?;
    let path = workflow_file(&root, opts.file.as_deref());
    let (_, parsed) = read(&path)?;
    let facts = lorx_actions::facts(&parsed.workflow);
    let plan = lorx_actions::plan(
        &parsed.workflow,
        &Trigger::Push {
            branch: branch(&root),
            changed: None,
        },
    );
    let errors = parsed.errors().count()
        + plan
            .problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count();
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "file": display_path(&path),
                "valid": errors == 0,
                "problems": parsed.problems.iter().chain(&plan.problems).collect::<Vec<_>>(),
                "facts": facts,
                "levels": plan.levels.iter().map(|l| l.iter().map(|i| &i.id).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "scheduled": plan.scheduled,
            }))?
        );
    } else {
        let style = Style {
            on: ui::use_color("auto"),
        };
        print_problems(&path, &parsed, Some(&plan), style);
        let warnings = parsed.problems.len() + plan.problems.len() - errors;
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
            println!(
                "{}{extra} · {} jobs in {} levels · {} per push · {} path-filtered · {} scheduled",
                style.green("Valid"),
                parsed.workflow.jobs.len(),
                facts.longest_chain,
                facts.jobs_per_push,
                facts.path_filtered,
                facts.scheduled
            );
        }
    }
    if errors > 0 {
        std::process::exit(1);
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
}

/// `bit run`: plans `.lorx/ci.yml` as a push from here would (or the jobs named, with what they
/// need) and runs it, skipping steps that already passed.
pub fn run(opts: RunOptions) -> Result<()> {
    let root = root()?;
    let path = workflow_file(&root, opts.file.as_deref());
    let (_, parsed) = read(&path)?;
    let style = Style {
        on: !opts.json && ui::use_color("auto"),
    };
    let branch = branch(&root);
    if !parsed.is_valid() {
        print_problems(&path, &parsed, None, style);
        bail!(
            "{} has errors: fix them first (bit ci check lists them)",
            display_path(&path)
        );
    }
    for name in &opts.jobs {
        if !parsed.workflow.jobs.contains_key(name) {
            let known: Vec<&str> = parsed.workflow.jobs.keys().map(String::as_str).collect();
            bail!(
                "there is no job “{name}” in {} (it has: {})",
                display_path(&path),
                known.join(", ")
            );
        }
    }
    let trigger = if !opts.jobs.is_empty() {
        Trigger::Manual {
            jobs: opts.jobs.clone(),
            branch: branch.clone(),
        }
    } else {
        Trigger::Push {
            branch: branch.clone(),
            changed: if opts.all { None } else { changed_files(&root) },
        }
    };
    let plan = lorx_actions::plan(&parsed.workflow, &trigger);
    if plan.problems.iter().any(|p| p.severity == Severity::Error) {
        print_problems(&path, &parsed, Some(&plan), style);
        bail!("the jobs cannot be planned");
    }
    // Warnings are worth seeing, never worth stopping for.
    print_problems(&path, &parsed, None, style);
    let store = store();

    if opts.list {
        return list(&root, &parsed, &plan, store.as_ref(), opts.json, style);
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
    let runner = LocalRunner {
        root: root.clone(),
        cache: store,
        reuse: !opts.no_cache,
        container: container_tool(),
    };
    let (tx, rx) = mpsc::channel();
    let report = std::thread::scope(|s| {
        let handle = s.spawn(|| {
            let r = runner.run(&parsed.workflow, &plan, &tx);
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
        std::process::exit(1);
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
        Event::StepCached { id, step } => eprintln!(
            "{} {} {step} {}",
            tag(id),
            style.green("✓"),
            style.dim("(cached: these inputs passed before)")
        ),
        Event::Line { id, line } => {
            eprintln!("{} {} {}", tag(id), style.dim("│"), ui::clean_line(line))
        }
        Event::JobFinished { .. } => {}
        Event::Stopping { failed } => eprintln!(
            "{} {} failed: the jobs after {} will not run",
            style.red("✗"),
            failed.join(", "),
            if failed.len() == 1 { "it" } else { "them" }
        ),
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
    parsed: &Parsed,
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
            let job = &parsed.workflow.jobs[&inst.job];
            let keys = step_keys(job, inst, &digest);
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
