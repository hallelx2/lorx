//! `bit runs`: CI runs on Lorx, over `/api/v1/repos/{owner}/{repo}/runs`.
//!
//! The repository is this checkout's Lorx remote, or `--repo owner/name`. Reads work signed
//! out on public repositories; cancel and rerun need a sign-in that can write runs.

use std::{collections::BTreeMap, thread, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use clap::{Args, Subcommand};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    api::{Api, ApiError},
    auth,
    target::{self, Target},
    ui::{self, Style, clean_line, clean_text},
};

/// How long `watch` waits between looks at a run that is still going.
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// Log pages: the API's largest.
const LOG_PAGE: u64 = 5000;

/// The repository is the one this checkout's remote points at on a Lorx host you are signed in
/// to (or LORX_HOST), unless --repo names another.
#[derive(Args, Debug)]
pub struct RunsArgs {
    /// The repository, as owner/name (default: this checkout's Lorx remote).
    #[arg(long, global = true, value_name = "OWNER/NAME")]
    pub repo: Option<lorx_core::RepoSlug>,
    /// The Lorx host (default: LORX_HOST, else the hosts you signed in to and then git.lorx.space,
    /// matched against this checkout's remotes).
    #[arg(long, global = true)]
    pub host: Option<String>,
    #[command(subcommand)]
    pub cmd: RunsCmd,
}

#[derive(Subcommand, Debug)]
pub enum RunsCmd {
    /// List runs: number, workflow, status, branch, trigger, when it started.
    #[command(visible_alias = "ls")]
    List {
        /// Only runs in this status: queued, running, passed, failed, cancelled or error.
        #[arg(long, short, value_parser = STATUSES)]
        status: Option<String>,
        /// Only runs of this branch.
        #[arg(long, short)]
        branch: Option<String>,
        /// At most this many.
        #[arg(long, short = 'L', default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..=10_000))]
        limit: u64,
        /// Print the runs as a JSON array (the list API's `items`).
        #[arg(long)]
        json: bool,
    },
    /// Show a run: status, trigger, timings, and each job with its steps.
    View {
        /// The run's number.
        run_id: i64,
        /// Print the API's JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print a run's logs. Without --job, every job's log, each under its name.
    Logs {
        /// The run's number.
        run_id: i64,
        /// Only this job: its name, its instance (`test (os=linux)`), or its id.
        #[arg(long, short)]
        job: Option<String>,
    },
    /// Follow a run until it finishes, printing status and new log lines as they come. Exits 1
    /// when the run did not pass.
    Watch {
        /// The run's number.
        run_id: i64,
        /// Only this job's logs (status is still the whole run's).
        #[arg(long, short)]
        job: Option<String>,
    },
    /// Cancel what of a run has not finished.
    Cancel {
        /// The run's number.
        run_id: i64,
    },
    /// Run a finished run again, as its next attempt.
    Rerun {
        /// The run's number.
        run_id: i64,
        /// Only the jobs that did not pass, and those that depend on them.
        #[arg(long)]
        failed_only: bool,
    },
}

const STATUSES: [&str; 6] = [
    "queued",
    "running",
    "passed",
    "failed",
    "cancelled",
    "error",
];

pub fn dispatch(args: RunsArgs) -> Result<()> {
    let mut ctx = Ctx::new(args.repo.as_ref(), args.host.as_deref())?;
    match args.cmd {
        RunsCmd::List {
            status,
            branch,
            limit,
            json,
        } => list(
            &ctx,
            ListOptions {
                status,
                branch,
                limit: limit as usize,
                json,
            },
        ),
        RunsCmd::View { run_id, json } => view(&ctx, run_id, json),
        RunsCmd::Logs { run_id, job } => logs(&ctx, run_id, job.as_deref()),
        RunsCmd::Watch { run_id, job } => watch(&mut ctx, run_id, job.as_deref()),
        RunsCmd::Cancel { run_id } => cancel(&ctx, run_id),
        RunsCmd::Rerun {
            run_id,
            failed_only,
        } => rerun(&ctx, run_id, failed_only),
    }
}

// ---------------------------------------------------------------------------------------------
// The API's shapes (crates/lorx-server/src/api/runs.rs).

#[derive(Debug, Clone, Deserialize)]
struct RunOut {
    number: i64,
    workflow: String,
    trigger: String,
    actor: Option<String>,
    commit: String,
    branch: Option<String>,
    status: String,
    attempt: i32,
    #[serde(default)]
    problems: Vec<Value>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Deserialize)]
struct StepOut {
    name: String,
    #[serde(default)]
    outcome: Option<String>,
    seconds: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct JobOut {
    id: String,
    key: String,
    job: String,
    status: String,
    ran_on: Option<String>,
    /// 0 after a rerun reset this job's logs; otherwise the attempt that last ran it.
    #[serde(default)]
    attempt: i32,
    #[serde(default)]
    steps: Vec<StepOut>,
    error: Option<String>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct RunDetail {
    #[serde(flatten)]
    run: RunOut,
    #[serde(default)]
    jobs: Vec<JobOut>,
}

#[derive(Debug, Deserialize)]
struct RunList {
    items: Vec<Value>,
    next_before: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct LogLine {
    seq: i64,
    line: String,
}

#[derive(Debug, Deserialize)]
struct JobLog {
    #[serde(default)]
    lines: Vec<LogLine>,
    finished: bool,
}

fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).context("the server's answer was not what bit expected")
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

fn finished(status: &str) -> bool {
    matches!(status, "passed" | "failed" | "cancelled" | "error")
}

fn job_matches(job: &JobOut, asked: &str) -> bool {
    job.id == asked || job.key == asked || job.job == asked
}

fn pick_jobs<'a>(jobs: &'a [JobOut], asked: Option<&str>) -> Result<Vec<&'a JobOut>> {
    let Some(asked) = asked else {
        return Ok(jobs.iter().collect());
    };
    let hit: Vec<&JobOut> = jobs.iter().filter(|j| job_matches(j, asked)).collect();
    if hit.is_empty() {
        let names = jobs
            .iter()
            .map(|j| j.key.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        bail!("no job “{asked}” in that run (jobs: {names})");
    }
    Ok(hit)
}

// ---------------------------------------------------------------------------------------------
// Errors in plain words.

fn explain(code: &str) -> Option<&'static str> {
    Some(match code {
        "run_in_progress" => "The run is still going: cancel it first (bit runs cancel <run>).",
        "run_not_rerunnable" => {
            "That run never started: its workflow has errors. Fix them and push."
        }
        _ => return None,
    })
}

fn failed(e: anyhow::Error, what: &str) -> anyhow::Error {
    match e.downcast::<ApiError>() {
        Ok(mut api) => {
            if let Some(why) = explain(&api.code) {
                api.hint = Some(match api.hint.take() {
                    Some(h) => format!("{why}\n  {h}"),
                    None => why.to_owned(),
                });
            }
            anyhow!("{what}: {api}")
        }
        Err(e) => e.context(what.to_owned()),
    }
}

// ---------------------------------------------------------------------------------------------
// Shared.

struct Ctx {
    target: Target,
    api: Api,
}

impl Ctx {
    fn new(repo: Option<&lorx_core::RepoSlug>, host: Option<&str>) -> Result<Self> {
        let target = target::resolve(repo, host)?;
        let mut ctx = Self {
            api: Api::new(&target.host, None)?,
            target,
        };
        ctx.refresh()?;
        Ok(ctx)
    }

    /// Reloads the stored credential, refreshing a device token that is about to expire.
    /// `watch` does this on every poll so a long run does not outlive the access token.
    fn refresh(&mut self) -> Result<()> {
        let token = auth::fresh_credential(&self.target.host)?.map(|c| c.secret().to_owned());
        self.api = Api::new(&self.target.host, token)?;
        Ok(())
    }

    fn runs_path(&self) -> String {
        format!("{}/runs", self.target.api())
    }

    fn run_path(&self, n: i64) -> String {
        format!("{}/runs/{n}", self.target.api())
    }

    fn detail(&self, n: i64) -> Result<(Value, RunDetail)> {
        let v = self.api.get(&self.run_path(n), &[]).map_err(|e| {
            failed(
                e,
                &format!("could not read run {n} in {}", self.target.slug()),
            )
        })?;
        let detail = parse(v.clone())?;
        Ok((v, detail))
    }

    fn log_page(&self, n: i64, job_id: &str, after: i64) -> Result<JobLog> {
        let v = self
            .api
            .get(
                &format!("{}/runs/{n}/jobs/{job_id}/log", self.target.api()),
                &[
                    ("after", after.to_string()),
                    ("limit", LOG_PAGE.to_string()),
                ],
            )
            .map_err(|e| failed(e, &format!("could not read the log of a job in run {n}")))?;
        parse(v)
    }

    /// Every line of a job's log after `after`, following pages until the job has no more
    /// waiting (or, when `until_finished` is false, until the pages run out).
    fn log_from(&self, n: i64, job_id: &str, after: i64) -> Result<(Vec<LogLine>, i64, bool)> {
        let mut cursor = after;
        let mut lines = Vec::new();
        loop {
            let page = self.log_page(n, job_id, cursor)?;
            let finished = page.finished;
            let empty = page.lines.is_empty();
            if let Some(last) = page.lines.last() {
                cursor = last.seq;
            }
            let full = page.lines.len() as u64 == LOG_PAGE;
            lines.extend(page.lines);
            if empty || !full {
                return Ok((lines, cursor, finished));
            }
        }
    }
}

fn style() -> Style {
    Style {
        on: ui::use_color("auto"),
    }
}

fn colored_status(style: Style, status: &str) -> String {
    let text = clean_line(status);
    match status {
        "passed" => style.green(&text),
        "failed" | "error" => style.red(&text),
        "running" => style.cyan(&text),
        "queued" | "waiting" => style.yellow(&text),
        "cancelled" | "not_run" | "cached" => style.dim(&text),
        _ => text,
    }
}

fn took(start: Option<DateTime<Utc>>, end: Option<DateTime<Utc>>) -> Option<String> {
    let (s, e) = (start?, end.unwrap_or_else(Utc::now));
    let secs = (e - s).num_seconds().max(0);
    Some(if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    })
}

fn when(t: Option<DateTime<Utc>>) -> String {
    t.map(ui::ago).unwrap_or_else(|| "—".into())
}

// ---------------------------------------------------------------------------------------------
// list

struct ListOptions {
    status: Option<String>,
    branch: Option<String>,
    limit: usize,
    json: bool,
}

fn list(ctx: &Ctx, opts: ListOptions) -> Result<()> {
    let mut items: Vec<Value> = Vec::new();
    let mut before: Option<i64> = None;
    while items.len() < opts.limit {
        let mut q = vec![("limit", (opts.limit - items.len()).min(100).to_string())];
        if let Some(s) = &opts.status {
            q.push(("status", s.clone()));
        }
        if let Some(b) = &opts.branch {
            q.push(("branch", b.clone()));
        }
        if let Some(n) = before {
            q.push(("before", n.to_string()));
        }
        let page: RunList =
            parse(ctx.api.get(&ctx.runs_path(), &q).map_err(|e| {
                failed(e, &format!("could not list runs in {}", ctx.target.slug()))
            })?)?;
        let empty = page.items.is_empty();
        items.extend(page.items);
        before = page.next_before;
        if before.is_none() || empty {
            break;
        }
    }
    items.truncate(opts.limit);
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }
    let runs: Vec<RunOut> = items.into_iter().map(parse).collect::<Result<_>>()?;
    if runs.is_empty() {
        let mut which = String::new();
        if let Some(s) = &opts.status {
            which.push_str(s);
            which.push(' ');
        }
        eprint!("No {which}runs in {}", ctx.target.slug());
        if let Some(b) = &opts.branch {
            eprint!(" on {b}");
        }
        eprintln!();
        return Ok(());
    }
    if !ui::stdout_is_terminal() {
        for r in &runs {
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                r.number,
                clean_line(&r.workflow),
                r.status,
                clean_line(r.branch.as_deref().unwrap_or("")),
                r.trigger,
                r.created_at.to_rfc3339()
            );
        }
        return Ok(());
    }
    let style = style();
    let rows: Vec<[String; 6]> = runs
        .iter()
        .map(|r| {
            [
                format!("#{}", r.number),
                clean_line(&r.workflow),
                r.status.clone(),
                clean_line(r.branch.as_deref().unwrap_or("")),
                r.trigger.clone(),
                ui::ago(r.created_at),
            ]
        })
        .collect();
    let widest = |i: usize, cap: usize| {
        rows.iter()
            .map(|r| ui::cols(&r[i]))
            .max()
            .unwrap_or(0)
            .min(cap)
    };
    let (w_num, w_wf, w_branch, w_trig, w_when) = (
        widest(0, 8),
        widest(1, 24),
        widest(3, 24),
        widest(4, 16),
        widest(5, 10),
    );
    for r in &rows {
        println!(
            "{}  {}  {}  {}  {}  {}",
            style.bold(&ui::pad(&r[0], w_num)),
            ui::pad(&ui::truncate(&r[1], w_wf), w_wf),
            colored_status(style, &r[2]),
            style.cyan(&ui::pad(&ui::truncate(&r[3], w_branch), w_branch)),
            ui::pad(&r[4], w_trig),
            style.dim(&ui::pad(&r[5], w_when)),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// view

fn view(ctx: &Ctx, n: i64, json_out: bool) -> Result<()> {
    let (raw, detail) = ctx.detail(n)?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&raw)?);
        return Ok(());
    }
    print_detail(&detail);
    Ok(())
}

fn print_detail(d: &RunDetail) {
    let style = style();
    let r = &d.run;
    println!(
        "{} {}  {}",
        style.bold(&format!("run #{}", r.number)),
        clean_line(&r.workflow),
        colored_status(style, &r.status)
    );
    let mut trigger = r.trigger.clone();
    if let Some(a) = &r.actor {
        trigger.push_str(&format!(" by {}", clean_line(a)));
    }
    println!(
        "{} · {} · {}",
        trigger,
        short(&r.commit),
        clean_line(r.branch.as_deref().unwrap_or("(no branch)"))
    );
    if r.attempt > 1 {
        println!("attempt {}", r.attempt);
    }
    println!(
        "created {} · started {} · finished {}{}",
        ui::ago(r.created_at),
        when(r.started_at),
        when(r.finished_at),
        took(r.started_at, r.finished_at)
            .map(|t| format!(" · {t}"))
            .unwrap_or_default()
    );
    if r.status == "error" {
        for p in &r.problems {
            let file = p["file"].as_str().unwrap_or("workflow");
            let line = p["line"].as_u64().unwrap_or(0);
            let msg = p["message"].as_str().unwrap_or("");
            println!("  {}:{}: {}", clean_line(file), line, clean_line(msg));
        }
    }
    if d.jobs.is_empty() {
        return;
    }
    println!();
    for j in &d.jobs {
        let mut extra = Vec::new();
        if let Some(on) = &j.ran_on {
            extra.push(format!("on {}", clean_line(on)));
        }
        if let Some(t) = took(j.started_at, j.finished_at) {
            extra.push(t);
        }
        println!(
            "  {}  {}{}",
            colored_status(style, &j.status),
            clean_line(&j.key),
            if extra.is_empty() {
                String::new()
            } else {
                format!("  {}", style.dim(&extra.join(" · ")))
            }
        );
        if let Some(err) = &j.error {
            println!("      {}", style.red(&clean_line(err)));
        }
        for s in &j.steps {
            let outcome = s.outcome.as_deref().unwrap_or("—");
            let secs = s.seconds.map(|n| format!("  {n:.1}s")).unwrap_or_default();
            println!(
                "      {}  {}{}",
                colored_status(style, outcome),
                clean_line(&s.name),
                style.dim(&secs)
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// logs

fn logs(ctx: &Ctx, n: i64, job: Option<&str>) -> Result<()> {
    let (_, detail) = ctx.detail(n)?;
    let jobs = pick_jobs(&detail.jobs, job)?;
    if jobs.is_empty() {
        eprintln!("Run {n} has no jobs.");
        return Ok(());
    }
    let many = jobs.len() > 1;
    for j in jobs {
        if many {
            println!("== {} ==", clean_line(&j.key));
        }
        let (lines, _, _) = ctx.log_from(n, &j.id, 0)?;
        if lines.is_empty() {
            eprintln!("(no log lines yet for {})", clean_line(&j.key));
            continue;
        }
        for line in lines {
            println!("{}", clean_text(&line.line));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// watch

fn watch(ctx: &mut Ctx, n: i64, job: Option<&str>) -> Result<()> {
    let mut last_status: Option<String> = None;
    let mut last_jobs: BTreeMap<String, String> = BTreeMap::new();
    let mut cursors: BTreeMap<String, i64> = BTreeMap::new();
    let mut attempt: Option<i32> = None;
    loop {
        ctx.refresh()?;
        let (_, detail) = ctx.detail(n)?;
        if attempt != Some(detail.run.attempt) {
            if attempt.is_some() {
                println!(
                    "run #{} started attempt {}",
                    detail.run.number, detail.run.attempt
                );
            }
            // A rerun keeps job ids and starts log sequence numbers again. Jobs whose logs
            // were kept (`--failed-only` leaves passed jobs alone) keep their cursors.
            for j in &detail.jobs {
                if j.attempt == 0 || !job_kept_logs(&j.status) {
                    cursors.insert(j.id.clone(), 0);
                    last_jobs.remove(&j.id);
                }
            }
            last_status = None;
            attempt = Some(detail.run.attempt);
        }
        if last_status.as_deref() != Some(detail.run.status.as_str()) {
            println!(
                "run #{} {}  {}",
                detail.run.number,
                clean_line(&detail.run.workflow),
                detail.run.status
            );
            last_status = Some(detail.run.status.clone());
        }
        let jobs = pick_jobs(&detail.jobs, job)?;
        let many = jobs.len() > 1 || job.is_none() && detail.jobs.len() > 1;
        for j in &jobs {
            let prev = last_jobs.get(&j.id).map(String::as_str);
            if prev != Some(j.status.as_str()) {
                println!("  {}  {}", j.status, clean_line(&j.key));
                last_jobs.insert(j.id.clone(), j.status.clone());
            }
            let after = *cursors.get(&j.id).unwrap_or(&0);
            let (lines, cursor, _) = ctx.log_from(n, &j.id, after)?;
            cursors.insert(j.id.clone(), cursor);
            for line in lines {
                if many {
                    println!("{}\t{}", clean_line(&j.key), clean_text(&line.line));
                } else {
                    println!("{}", clean_text(&line.line));
                }
            }
        }
        if finished(&detail.run.status) {
            // One last read: lines written as the run finished.
            for j in pick_jobs(&detail.jobs, job)? {
                let after = *cursors.get(&j.id).unwrap_or(&0);
                let (lines, _, _) = ctx.log_from(n, &j.id, after)?;
                for line in lines {
                    if many {
                        println!("{}\t{}", clean_line(&j.key), clean_text(&line.line));
                    } else {
                        println!("{}", clean_text(&line.line));
                    }
                }
            }
            // A rerun may have started after the terminal status we just printed.
            ctx.refresh()?;
            let (_, again) = ctx.detail(n)?;
            if again.run.attempt != detail.run.attempt || !finished(&again.run.status) {
                continue;
            }
            if detail.run.status == "passed" {
                return Ok(());
            }
            return Err(crate::Exit(1).into());
        }
        thread::sleep(WATCH_EVERY);
    }
}

/// Jobs a `--failed-only` rerun leaves alone: their logs stay, so watch keeps its cursor.
fn job_kept_logs(status: &str) -> bool {
    matches!(status, "passed" | "cached")
}

// ---------------------------------------------------------------------------------------------
// cancel, rerun

fn cancel(ctx: &Ctx, n: i64) -> Result<()> {
    let v = ctx
        .api
        .post(&format!("{}/cancel", ctx.run_path(n)), json!({}))
        .map_err(|e| failed(e, &format!("could not cancel run {n}")))?;
    let d: RunDetail = parse(v)?;
    println!(
        "Cancelled run #{} in {}: {}",
        d.run.number,
        ctx.target.slug(),
        d.run.status
    );
    Ok(())
}

fn rerun(ctx: &Ctx, n: i64, failed_only: bool) -> Result<()> {
    let v = ctx
        .api
        .post(
            &format!("{}/rerun", ctx.run_path(n)),
            json!({ "failed_only": failed_only }),
        )
        .map_err(|e| failed(e, &format!("could not rerun run {n}")))?;
    let d: RunDetail = parse(v)?;
    println!(
        "Started attempt {} of run #{} in {}: {}",
        d.run.attempt,
        d.run.number,
        ctx.target.slug(),
        d.run.status
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct Cli {
        #[command(flatten)]
        runs: RunsArgs,
    }

    fn parse_cli(args: &[&str]) -> RunsArgs {
        Cli::try_parse_from(std::iter::once("bit").chain(args.iter().copied()))
            .unwrap()
            .runs
    }

    #[test]
    fn list_takes_status_branch_limit_and_json() {
        let a = parse_cli(&[
            "list", "--status", "failed", "--branch", "main", "--limit", "10", "--json",
        ]);
        match a.cmd {
            RunsCmd::List {
                status,
                branch,
                limit,
                json,
            } => {
                assert_eq!(status.as_deref(), Some("failed"));
                assert_eq!(branch.as_deref(), Some("main"));
                assert_eq!(limit, 10);
                assert!(json);
            }
            other => panic!("{other:?}"),
        }
        assert!(a.repo.is_none());
    }

    #[test]
    fn repo_and_host_are_global() {
        let a = parse_cli(&[
            "--repo",
            "anna/app",
            "--host",
            "https://git.lorx.space",
            "view",
            "12",
            "--json",
        ]);
        assert_eq!(
            a.repo
                .as_ref()
                .map(|r| format!("{}/{}", r.owner, r.name))
                .as_deref(),
            Some("anna/app")
        );
        assert_eq!(a.host.as_deref(), Some("https://git.lorx.space"));
        match a.cmd {
            RunsCmd::View { run_id, json } => {
                assert_eq!(run_id, 12);
                assert!(json);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn logs_and_watch_take_a_job() {
        match parse_cli(&["logs", "3", "--job", "test"]).cmd {
            RunsCmd::Logs { run_id, job } => {
                assert_eq!(run_id, 3);
                assert_eq!(job.as_deref(), Some("test"));
            }
            other => panic!("{other:?}"),
        }
        match parse_cli(&["watch", "3"]).cmd {
            RunsCmd::Watch { run_id, job } => {
                assert_eq!(run_id, 3);
                assert!(job.is_none());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn cancel_and_rerun_parse() {
        match parse_cli(&["cancel", "9"]).cmd {
            RunsCmd::Cancel { run_id } => assert_eq!(run_id, 9),
            other => panic!("{other:?}"),
        }
        match parse_cli(&["rerun", "9", "--failed-only"]).cmd {
            RunsCmd::Rerun {
                run_id,
                failed_only,
            } => {
                assert_eq!(run_id, 9);
                assert!(failed_only);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn view_without_a_run_is_rejected() {
        assert!(Cli::try_parse_from(["bit", "view"]).is_err());
        assert!(Cli::try_parse_from(["bit", "list", "--status", "nope"]).is_err());
        assert!(Cli::try_parse_from(["bit", "unknown"]).is_err());
    }

    #[test]
    fn jobs_match_name_key_or_id() {
        let job = JobOut {
            id: "01ABC".into(),
            key: "test (os=linux)".into(),
            job: "test".into(),
            status: "passed".into(),
            ran_on: None,
            attempt: 1,
            steps: vec![],
            error: None,
            started_at: None,
            finished_at: None,
        };
        assert!(job_matches(&job, "test"));
        assert!(job_matches(&job, "test (os=linux)"));
        assert!(job_matches(&job, "01ABC"));
        assert!(!job_matches(&job, "lint"));
        assert!(finished("failed"));
        assert!(!finished("running"));
        assert!(job_kept_logs("passed"));
        assert!(job_kept_logs("cached"));
        assert!(!job_kept_logs("waiting"));
        assert!(!job_kept_logs("failed"));
    }

    #[test]
    fn a_list_page_needs_items() {
        assert!(parse::<RunList>(json!({"next_before": null})).is_err());
        let page: RunList = parse(json!({"items": [], "next_before": null})).unwrap();
        assert!(page.items.is_empty());
        assert!(page.next_before.is_none());
    }
}
