//! A machine that runs Lorx CI jobs (HAL-1612), as `bit runner` and as the `lorx-runner` binary.
//!
//! `register <host> --token lorx_rr_…` trades a one-time registration token for this runner's
//! own credential (kept in a 0600 file). `run` then loops: lease a
//! job, fetch its commit into a fresh directory with the job's own token, run it with the same
//! engine as `bit run` (lorx-actions), send its log as it goes, keep the lease with heartbeats
//! (stopping at once if the job is cancelled), and report how it went.
//!
//! Ctrl-C once: finish the job in hand and stop taking new ones. Twice: stop now (the server
//! gives the job to another runner when the lease runs out).

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use lorx_actions::{
    cache::Store,
    local::{Event, JobOutcome, JobResult, LocalRunner, StepOutcome, container_tool},
    spec::JobSpec,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How the program embedding the runner names itself: its command (`bit runner`,
/// `lorx-runner`) in what the runner tells people, and its version in what it tells the server.
#[derive(Debug, Clone)]
pub struct Identity {
    pub command: String,
    pub version: String,
}

static IDENTITY: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();

/// Sets the identity once, before anything else is called.
pub fn identify(identity: Identity) {
    let _ = IDENTITY.set(identity);
}

fn identity() -> &'static Identity {
    IDENTITY.get_or_init(|| Identity {
        command: "lorx-runner".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

#[derive(Serialize, Deserialize)]
struct Config {
    host: String,
    id: String,
    credential: String,
    name: String,
    labels: Vec<String>,
}

fn config_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("LORX_RUNNER_CONFIG") {
        return Ok(PathBuf::from(p));
    }
    Ok(dirs::config_dir()
        .context("no config directory on this system")?
        .join("lorx-runner")
        .join("runner.json"))
}

fn data_dir() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("LORX_RUNNER_DATA") {
        return Ok(PathBuf::from(p));
    }
    Ok(dirs::data_local_dir()
        .context("no data directory on this system")?
        .join("lorx-runner"))
}

fn load_config() -> Result<Config> {
    let path = config_path()?;
    let text = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "this runner isn't registered ({} is missing): run {} register <host> --token lorx_rr_…",
            path.display(),
            identity().command
        )
    })?;
    serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))
}

/// Written only readable by this user: the credential lets its holder take jobs (and code).
fn save_config(c: &Config) -> Result<()> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    // Created readable by this user only, before a byte of the credential is in it.
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600);
    }
    {
        use std::io::Write;
        let mut f = open
            .open(&tmp)
            .with_context(|| format!("writing {}", tmp.display()))?;
        f.write_all(&serde_json::to_vec_pretty(c)?)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

fn os() -> String {
    std::env::consts::OS.to_owned()
}

fn arch() -> String {
    match std::env::consts::ARCH {
        "x86_64" => "x64".to_owned(),
        "aarch64" => "arm64".to_owned(),
        a => a.to_owned(),
    }
}

fn machine_name() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "runner".to_owned())
}

fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(format!("lorx-runner/{}", identity().version))
        .timeout(Duration::from_secs(60))
        .build()?)
}

/// The server's words for a refusal: `message (code)`.
fn refusal(res: reqwest::blocking::Response) -> anyhow::Error {
    let status = res.status();
    let body: Value = res.json().unwrap_or(Value::Null);
    match (
        body["error"]["message"].as_str(),
        body["error"]["code"].as_str(),
    ) {
        (Some(m), Some(c)) => anyhow::anyhow!("{m} ({c})"),
        _ => anyhow::anyhow!("the server answered {status}"),
    }
}

pub fn register(host: &str, token: &str, name: Option<String>, labels: Vec<String>) -> Result<()> {
    let host = host.trim_end_matches('/').to_owned();
    let name = name.unwrap_or_else(machine_name);
    let res = client()?
        .post(format!("{host}/api/v1/runner/register"))
        .json(&json!({
            "token": token.trim(),
            "name": name,
            "labels": labels,
            "os": os(),
            "arch": arch(),
            "version": identity().version,
        }))
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if !res.status().is_success() {
        return Err(refusal(res));
    }
    let body: Value = res.json()?;
    let config = Config {
        host: host.clone(),
        id: body["id"].as_str().unwrap_or_default().to_owned(),
        credential: body["credential"]
            .as_str()
            .context("the server sent no credential")?
            .to_owned(),
        name: name.clone(),
        labels: body["runner"]["labels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| l.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or(labels),
    };
    save_config(&config)?;
    println!(
        "Registered {name} with {host} (labels: {}). Start it with: {} run",
        config.labels.join(", "),
        identity().command
    );
    Ok(())
}

/// Talks to the server as this runner.
struct Api {
    http: reqwest::blocking::Client,
    config: Config,
}

impl Api {
    fn post(&self, path: &str, body: Value) -> Result<reqwest::blocking::Response> {
        self.http
            .post(format!("{}/api/v1{path}", self.config.host))
            .bearer_auth(&self.config.credential)
            .json(&body)
            .send()
            .with_context(|| format!("could not reach {}", self.config.host))
    }

    /// A job, or `None` when there was none within the wait.
    /// Waits up to `wait` (at most 30 s, the server's limit) for a job.
    fn lease(&self, wait: Duration) -> Result<Option<Value>> {
        let res = self
            .http
            .post(format!("{}/api/v1/runner/lease", self.config.host))
            .bearer_auth(&self.config.credential)
            .timeout(Duration::from_secs(90))
            .json(&json!({
                "labels": self.config.labels,
                "os": os(),
                "arch": arch(),
                "version": identity().version,
                "wait_secs": wait.as_secs().clamp(1, 30),
            }))
            .send()
            .with_context(|| format!("could not reach {}", self.config.host))?;
        match res.status() {
            reqwest::StatusCode::NO_CONTENT => Ok(None),
            s if s.is_success() => Ok(Some(res.json()?)),
            _ => Err(refusal(res)),
        }
    }
}

/// Fetches `commit` into `dir` with the job's token (sent as a header from the environment:
/// never on the command line, in a URL or on disk).
fn checkout(dir: &Path, url: &str, token: &str, commit: &str) -> Result<()> {
    let git = |args: &[&str]| -> Result<std::process::Output> {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!("Authorization: Bearer {token}"),
            )
            .output()
            .context("running git (is it installed?)")
    };
    let ok = |o: std::process::Output, what: &str| -> Result<()> {
        if o.status.success() {
            Ok(())
        } else {
            bail!("{what}: {}", String::from_utf8_lossy(&o.stderr).trim())
        }
    };
    ok(git(&["init", "-q"])?, "git init")?;
    ok(git(&["remote", "add", "origin", url])?, "git remote add")?;
    // The commit itself, shallow; a server that won't serve a bare commit gets every branch
    // and tag instead, and the commit is checked out from those.
    let direct = git(&["fetch", "-q", "--depth=1", "origin", commit])?;
    if !direct.status.success() {
        ok(
            git(&[
                "fetch",
                "-q",
                "origin",
                "+refs/heads/*:refs/remotes/origin/*",
                "+refs/tags/*:refs/tags/*",
            ])?,
            "git fetch",
        )?;
    }
    ok(
        git(&["checkout", "-q", "--detach", commit])?,
        "git checkout",
    )
}

/// Log lines waiting to be sent, and how many have gone.
struct Outbox {
    lines: Vec<String>,
    last_sent: Instant,
}

fn outcome_word(o: JobOutcome) -> &'static str {
    match o {
        JobOutcome::Passed => "passed",
        JobOutcome::Cached => "cached",
        JobOutcome::Cancelled => "cancelled",
        JobOutcome::Failed | JobOutcome::NotRun => "failed",
    }
}

fn step_word(o: &StepOutcome) -> String {
    match o {
        StepOutcome::Passed { seconds } => format!("passed in {seconds:.1}s"),
        StepOutcome::Cached => "skipped: passed before with the same inputs".to_owned(),
        StepOutcome::Failed {
            code: Some(c),
            seconds,
        } => format!("failed (exit {c}) after {seconds:.1}s"),
        StepOutcome::Failed { seconds, .. } => format!("failed after {seconds:.1}s"),
        StepOutcome::TimedOut { seconds } => format!("timed out after {seconds:.1}s"),
        StepOutcome::Cancelled { seconds } => format!("cancelled after {seconds:.1}s"),
        StepOutcome::NotRun => "not run".to_owned(),
    }
}

/// Runs one leased job to the end and reports it.
fn run_job(api: &Api, job: &Value, stop_now: &AtomicBool) -> Result<()> {
    let id = job["id"]
        .as_str()
        .context("a job without an id")?
        .to_owned();
    let key = job["key"].as_str().unwrap_or(&id).to_owned();
    let run = &job["run"];
    let spec: JobSpec =
        serde_json::from_value(job["spec"].clone()).context("reading the job's spec")?;
    let beat_every = Duration::from_secs(job["heartbeat_every_secs"].as_u64().unwrap_or(15).max(1));
    println!(
        "Running {key} of {} #{} ({} @ {})",
        run["repo"].as_str().unwrap_or("?"),
        run["number"],
        run["workflow"].as_str().unwrap_or("?"),
        run["commit"]
            .as_str()
            .unwrap_or("?")
            .get(..10)
            .unwrap_or("?"),
    );

    let work = data_dir()?.join("work").join(&id);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let cleanup = scopeguard(work.clone());

    let send_lines = |lines: &mut Vec<String>| send_log(api, &id, lines);
    let finish = |outcome: &str, result: Value| -> Result<()> {
        let res = api.post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": outcome, "result": result }),
        )?;
        match res.status() {
            s if s.is_success() => Ok(()),
            reqwest::StatusCode::CONFLICT => {
                println!("  {key}: no longer ours to finish (cancelled or given away)");
                Ok(())
            }
            _ => Err(refusal(res)),
        }
    };

    // 1. The code.
    let url = job["clone"]["url"].as_str().context("no clone url")?;
    let token = job["clone"]["token"].as_str().context("no clone token")?;
    let commit = run["commit"].as_str().context("no commit")?;
    if let Err(e) = checkout(&work, url, token, commit) {
        let line = format!("(lorx-runner: could not fetch {commit}: {e:#})");
        send_lines(&mut vec![line.clone()]);
        return finish(
            "failed",
            json!({ "id": key, "outcome": "failed", "steps": [], "seconds": 0.0, "error": line }),
        );
    }

    // 2. The job, on its own thread; this one sends the log and keeps the lease.
    let cancel = Arc::new(AtomicBool::new(false));
    let cache = Some(Store::new(data_dir()?.join("cache")));
    let runner = LocalRunner {
        root: work.clone(),
        cache,
        reuse: true,
        container: container_tool(),
        cancel: Some(cancel.clone()),
        // run_spec names the job `workflow:job` itself.
        workflow: None,
    };
    let workflow = run["workflow"].as_str().map(str::to_owned);
    let (tx, rx) = mpsc::channel::<Event>();
    let handle = std::thread::spawn({
        let spec = spec.clone();
        move || runner.run_spec(&spec, workflow.as_deref(), &tx)
    });
    let mut out = Outbox {
        lines: Vec::new(),
        last_sent: Instant::now(),
    };
    let mut last_beat = Instant::now();
    let mut lost = false;
    let result: JobResult = loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Event::StepStarted { step, .. }) => out.lines.push(format!("▶ {step}")),
            Ok(Event::StepCached { step, .. }) => out.lines.push(format!(
                "▶ {step}: skipped, it passed before with the same inputs"
            )),
            Ok(Event::Line { line, .. }) => out.lines.push(line),
            Ok(Event::JobFinished { result }) => {
                for s in &result.steps {
                    if !matches!(s.outcome, StepOutcome::Cached) {
                        out.lines
                            .push(format!("■ {}: {}", s.name, step_word(&s.outcome)));
                    }
                }
                if let Some(e) = &result.error {
                    out.lines.push(format!("(lorx-runner: {e})"));
                }
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("the job's thread panicked"))?;
            }
        }
        if stop_now.load(Ordering::Relaxed) {
            cancel.store(true, Ordering::Relaxed);
        }
        if !out.lines.is_empty()
            && (out.lines.len() >= 200 || out.last_sent.elapsed() >= Duration::from_millis(500))
        {
            send_lines(&mut out.lines);
            out.last_sent = Instant::now();
        }
        if last_beat.elapsed() >= beat_every {
            last_beat = Instant::now();
            match api.post(&format!("/runner/jobs/{id}/heartbeat"), json!({})) {
                Ok(res) if res.status().is_success() => {
                    let body: Value = res.json().unwrap_or(Value::Null);
                    if body["continue"] == Value::Bool(false) {
                        println!("  {key}: cancelled on the server, stopping it");
                        lost = true;
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                Ok(res) => eprintln!("  heartbeat refused: {}", refusal(res)),
                Err(e) => eprintln!("  heartbeat failed: {e:#}"),
            }
        }
    };
    if !out.lines.is_empty() && !lost {
        send_lines(&mut out.lines);
    }
    let word = outcome_word(result.outcome);
    println!("  {key}: {word} in {:.1}s", result.seconds);
    drop(cleanup);
    if lost {
        return Ok(());
    }
    finish(word, serde_json::to_value(&result)?)
}

/// The most a log call carries: well inside the server's 2 MB request limit.
const LOG_BATCH_LINES: usize = 1_000;
const LOG_BATCH_BYTES: usize = 1_000_000;
/// The server keeps this much of a line; sending more is waste.
const LOG_LINE_CHARS: usize = 8_192;
/// Lines waiting while the server can't be reached. Past it the oldest go, with a note.
const LOG_PENDING_MAX: usize = 20_000;

/// Sends `lines` in batches, removing each batch once the server has it. A batch the server
/// refuses (4xx) is dropped with a note rather than retried forever; one that couldn't be
/// delivered (no answer, 5xx) stays, in front, for the next call.
fn send_log(api: &Api, id: &str, lines: &mut Vec<String>) {
    for l in lines.iter_mut() {
        // Bytes are at least characters: only a line this long can be over.
        if l.len() > LOG_LINE_CHARS {
            *l = l.chars().take(LOG_LINE_CHARS).collect();
        }
    }
    while !lines.is_empty() {
        // Measured as sent: JSON escapes control bytes (up to six times as long), quotes and
        // backslashes, so the raw length would undercount.
        let sent = |l: &String| serde_json::to_string(l).map_or(l.len() * 6, |j| j.len()) + 1;
        let (mut n, mut bytes) = (0, 0);
        while n < lines.len()
            && n < LOG_BATCH_LINES
            && (n == 0 || bytes + sent(&lines[n]) <= LOG_BATCH_BYTES)
        {
            bytes += sent(&lines[n]);
            n += 1;
        }
        match api.post(
            &format!("/runner/jobs/{id}/logs"),
            json!({ "lines": &lines[..n] }),
        ) {
            Ok(res) if res.status().is_success() => {
                lines.drain(..n);
            }
            // Timeouts and rate limits (often a proxy's) are for trying again.
            Ok(res)
                if res.status().is_client_error()
                    && !matches!(res.status().as_u16(), 408 | 429) =>
            {
                let why = refusal(res);
                eprintln!("  the server refused {n} log lines ({why}); leaving them out");
                lines.drain(..n);
            }
            Ok(res) => {
                eprintln!("  sending the log failed: {}", refusal(res));
                break;
            }
            Err(e) => {
                eprintln!("  sending the log failed: {e:#}");
                break;
            }
        }
    }
    if lines.len() > LOG_PENDING_MAX {
        let gone = lines.len() - LOG_PENDING_MAX;
        lines.drain(..gone);
        lines.insert(
            0,
            format!("(lorx-runner: {gone} lines lost while the server couldn't be reached)"),
        );
    }
}

/// Removes the job's directory when dropped.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scopeguard(p: PathBuf) -> Cleanup {
    Cleanup(p)
}

/// Takes jobs until Ctrl-C, or (`once`) after one job, or (`idle_exit`) once that long has
/// passed with no job: a cloud runner's service then powers the machine off, so it costs nothing
/// until Lorx starts it again.
pub fn run(once: bool, idle_exit: Option<Duration>) -> Result<()> {
    let config = load_config()?;
    let api = Api {
        http: client()?,
        config,
    };
    // First Ctrl-C: finish the job in hand, take no more. Second: stop now.
    let presses = Arc::new(AtomicUsize::new(0));
    let stop_now = Arc::new(AtomicBool::new(false));
    {
        let presses = presses.clone();
        let stop_now = stop_now.clone();
        let flag = Arc::new(AtomicBool::new(false));
        signal_hook::flag::register(signal_hook::consts::SIGINT, flag.clone())?;
        signal_hook::flag::register(signal_hook::consts::SIGTERM, flag.clone())?;
        std::thread::spawn(move || {
            loop {
                if flag.swap(false, Ordering::Relaxed) {
                    let n = presses.fetch_add(1, Ordering::Relaxed) + 1;
                    if n == 1 {
                        eprintln!(
                            "Finishing the job in hand, then stopping (Ctrl-C again to stop now)."
                        );
                    } else {
                        stop_now.store(true, Ordering::Relaxed);
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    println!(
        "{} is taking jobs from {} (labels: {}). Ctrl-C to stop.",
        api.config.name,
        api.config.host,
        api.config.labels.join(", ")
    );
    if let Some(d) = idle_exit {
        println!("It stops after {} with no job.", say_duration(d));
    }
    // A mark from an earlier idle stop is not about this run.
    let _ = std::fs::remove_file(data_dir()?.join("idle-exited"));
    let mut backoff = Duration::from_secs(1);
    let mut idle_since = Instant::now();
    loop {
        if presses.load(Ordering::Relaxed) > 0 {
            return Ok(());
        }
        if let Some(d) = idle_exit
            && idle_since.elapsed() >= d
        {
            println!("No job for {}: stopping.", say_duration(d));
            // Tells what runs this (a cloud machine's service) that it stopped for want of
            // work, so the machine can power off; any other stop leaves no mark.
            let mark = data_dir()?.join("idle-exited");
            if let Some(dir) = mark.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&mark, format!("{}\n", chrono_free_now()))?;
            return Ok(());
        }
        // Never wait past the idle deadline.
        let wait = idle_exit.map_or(Duration::from_secs(30), |d| {
            d.saturating_sub(idle_since.elapsed())
                .max(Duration::from_secs(1))
        });
        match api.lease(wait) {
            Ok(Some(job)) => {
                backoff = Duration::from_secs(1);
                if let Err(e) = run_job(&api, &job, &stop_now) {
                    eprintln!("  job failed to report: {e:#}");
                }
                if once || stop_now.load(Ordering::Relaxed) {
                    return Ok(());
                }
                idle_since = Instant::now();
            }
            Ok(None) => {}
            Err(e) => {
                let msg = format!("{e:#}");
                eprintln!("  {msg}");
                if msg.contains("invalid_runner_credential") {
                    bail!("this runner was removed on the server: register it again");
                }
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(60));
            }
        }
    }
}

/// Seconds since the Unix epoch, for the idle mark.
fn chrono_free_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn say_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        s if s % 3600 == 0 && s > 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 && s > 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// Reads `90s`, `15m`, `2h` (or plain seconds).
pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let t = text.trim();
    let (n, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u64 = n
        .parse()
        .map_err(|_| format!("{text:?}: expected a number with s, m or h, like 15m"))?;
    let secs = match unit {
        "" | "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        _ => return Err(format!("{text:?}: expected s, m or h, like 15m")),
    };
    if secs == 0 {
        return Err("it must be more than zero".into());
    }
    Ok(Duration::from_secs(secs))
}

/// Which host this runner is registered with, and as what.
pub fn status() -> Result<()> {
    let c = load_config()?;
    println!(
        "{} ({}) on {}, labels: {}",
        c.name,
        c.id,
        c.host,
        c.labels.join(", ")
    );
    Ok(())
}
