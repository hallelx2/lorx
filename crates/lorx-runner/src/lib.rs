//! A machine that runs Lorx CI jobs (HAL-1612), as `bit runner` and as the `lorx-runner` binary.
//!
//! `register <host> --token lorx_rr_…` trades a one-time registration token for this runner's
//! own credential (kept in a 0600 file). `run` then loops: lease a
//! job, bring its slot's checkout to the job's commit with the job's own token, run it with the
//! same engine as `bit run` (lorx-actions), send its log as it goes, keep the lease with
//! heartbeats, and report how it went. Beside the jobs it holds `GET /runner/stream` open, so a
//! job cancelled or given away on the server stops at once (HAL-2181); a heartbeat says so too,
//! for when the stream is down or the server does not offer it.
//!
//! It runs up to `slots` jobs at once (HAL-2187): jobs the planner put in one level run side by
//! side rather than one after another. Each slot keeps its checkout and the job's `cache:`
//! directories between jobs ([`space`]), within a cap on disk use.
//!
//! Ctrl-C once: finish the jobs in hand and stop taking new ones. Twice: stop now (the server
//! gives the jobs to another runner when their leases run out).

pub mod labels;
pub mod service;
pub mod space;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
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
use zeroize::Zeroizing;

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
            "this runner isn't registered ({} is missing): run {} install --token lorx_rr_… (or {} register <host> --token lorx_rr_…)",
            path.display(),
            identity().command,
            identity().command
        )
    })?;
    serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))
}

/// Held across register and save so two installs cannot redeem two tokens and then fight over
/// the same config file.
struct ConfigLock {
    _file: std::fs::File,
}

fn lock_config() -> Result<ConfigLock> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock_path = path.with_extension("lock");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("locking {}", lock_path.display()))?;
    file.lock()
        .with_context(|| format!("locking {}", lock_path.display()))?;
    Ok(ConfigLock { _file: file })
}

/// Written only readable by this user: the credential lets its holder take jobs (and code).
fn save_config(c: &Config) -> Result<()> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = unique_tmp(&path);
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

fn unique_tmp(path: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!(
        "{}.{}.{nanos}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("runner.json"),
        std::process::id()
    );
    path.with_file_name(name)
}

/// A host URL the runner may send a token or credential to. HTTPS, or HTTP to loopback.
pub fn check_host(host: &str) -> Result<String> {
    let host = host.trim().trim_end_matches('/');
    if host.is_empty() {
        bail!("no host given");
    }
    let with_scheme = if host.starts_with("http://") || host.starts_with("https://") {
        host.to_owned()
    } else {
        format!("https://{host}")
    };
    let (scheme, rest) = with_scheme.split_once("://").unwrap_or(("", ""));
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('@')
        || rest.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        bail!(
            "{host:?} is not a host: give a URL like https://git.lorx.space or http://localhost:4040"
        );
    }
    if scheme == "http" && !is_loopback(rest) && std::env::var_os("LORX_INSECURE_HTTP").is_none() {
        bail!(
            "{host:?} uses plain http, which would send the runner token unencrypted. Use https (or set LORX_INSECURE_HTTP=1 if you really mean it)"
        );
    }
    Ok(format!("{scheme}://{rest}"))
}

fn is_loopback(authority: &str) -> bool {
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.rsplit_once(':').map_or(authority, |(h, _)| h)
    };
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn os() -> String {
    labels::os()
}

fn arch() -> String {
    labels::arch()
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

pub fn register(
    host: &str,
    token: &str,
    name: Option<String>,
    user_labels: Vec<String>,
) -> Result<()> {
    let _lock = lock_config()?;
    let host = check_host(host)?;
    let name = name.unwrap_or_else(machine_name);
    let labels = labels::cap_labels(labels::merge_labels(&user_labels, &labels::auto_labels()));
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
            .unwrap_or_else(|| labels.clone()),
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
    /// The jobs in hand, by id: how the stream stops one.
    jobs: std::sync::Mutex<HashMap<String, Arc<Control>>>,
}

/// One job in hand, as the stream and its own thread share it.
struct Control {
    key: String,
    /// Set to stop the job's step now.
    cancel: Arc<AtomicBool>,
    /// The server no longer counts it as this runner's: nothing is reported for it.
    lost: AtomicBool,
}

/// Takes a job out of [`Api::jobs`] when it ends, however it ends, or just before it is
/// reported (the server's news of the report is then not taken for a stop). Only its own entry:
/// the same job leased again by this runner has its own.
struct Held<'a> {
    api: &'a Api,
    id: String,
    control: Arc<Control>,
}

impl Held<'_> {
    fn release(&self) {
        let mut jobs = self.api.jobs.lock().expect("never poisoned");
        if jobs
            .get(&self.id)
            .is_some_and(|c| Arc::ptr_eq(c, &self.control))
        {
            jobs.remove(&self.id);
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.release();
    }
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
                "labels": labels::cap_labels(labels::offered_labels(&self.config.labels)),
                "os": os(),
                "arch": arch(),
                "version": identity().version,
                "wait_secs": wait.as_secs().clamp(1, 30),
                // Tells the server this runner puts a lease's secrets in the step
                // environment. Older runners omit it and must not be given the values.
                "secrets": true,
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

/// Brings `dir` to `commit` with the job's token (sent as a header from the environment: never
/// on the command line, in a URL or on disk). A checkout left by the slot's last job is updated
/// in place and cleaned of everything the commit doesn't have, so it is as a fresh one would be
/// but files that didn't change keep their times (and a build tool's incremental state holds).
/// Anything wrong with the old one, and it starts afresh.
fn checkout(dir: &Path, url: &str, token: &str, commit: &str) -> Result<()> {
    if dir.join(".git").is_dir() {
        match fetch_and_check_out(dir, url, token, commit, true) {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("  the kept checkout could not be updated ({e:#}): starting it afresh");
                std::fs::remove_dir_all(dir)
                    .with_context(|| format!("removing {}", dir.display()))?;
            }
        }
    }
    std::fs::create_dir_all(dir)?;
    fetch_and_check_out(dir, url, token, commit, false)
}

/// git in `dir` with the job's token (a header from the environment) and the repository's own
/// hooks and fsmonitor off: settings from the environment win over whatever a job left in `.git`.
fn git_in(dir: &Path, token: &str, args: &[&str]) -> Result<std::process::Output> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_COUNT", "4")
        .env("GIT_CONFIG_KEY_0", "http.extraHeader")
        .env(
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Bearer {token}"),
        )
        .env("GIT_CONFIG_KEY_1", "core.hooksPath")
        .env(
            "GIT_CONFIG_VALUE_1",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_KEY_2", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_2", "false")
        // A fetch's automatic gc runs before the fetch returns, never left running in the
        // background: one detached by the head's fetch pruned the base `fetch_base` had just
        // found, while the job's review was starting (run #80, HAL-5688).
        .env("GIT_CONFIG_KEY_3", "gc.autoDetach")
        .env("GIT_CONFIG_VALUE_3", "false")
        .output()
        .context("running git (is it installed?)")
}

/// The ref that holds a job's base in a kept checkout. Fetched by its id, a commit is held by
/// nothing but FETCH_HEAD, which gc doesn't count: once it is two weeks old, gc prunes it.
const BASE_REF: &str = "refs/lorx/base";

/// Fetches `base` (shallow) into a checkout that has the job's commit, so a step can compare the
/// two trees (`bit review --base "$LORX_BASE"`). The review needs the trees, not the history
/// between them. Already there (the commit's own parent, say), it fetches nothing.
///
/// Either way the base ends up held by [`BASE_REF`]. A kept checkout once had a base from an
/// earlier job, 27 days old and held by no ref. This found it, and gc then pruned it before the
/// review read it (run #80, HAL-5688).
fn fetch_base(dir: &Path, token: &str, base: &str) -> Result<()> {
    let have = git_in(
        dir,
        token,
        &["cat-file", "-e", &format!("{base}^{{commit}}")],
    )?;
    if !have.status.success() {
        let out = git_in(dir, token, &["fetch", "-q", "--depth=1", "origin", base])?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim())
        }
    }
    let pin = git_in(dir, token, &["update-ref", BASE_REF, base])?;
    if pin.status.success() {
        Ok(())
    } else {
        bail!(
            "holding the base in {BASE_REF}: {}",
            String::from_utf8_lossy(&pin.stderr).trim()
        )
    }
}

fn fetch_and_check_out(dir: &Path, url: &str, token: &str, commit: &str, kept: bool) -> Result<()> {
    let git = |args: &[&str]| git_in(dir, token, args);
    let ok = |o: std::process::Output, what: &str| -> Result<()> {
        if o.status.success() {
            Ok(())
        } else {
            bail!("{what}: {}", String::from_utf8_lossy(&o.stderr).trim())
        }
    };
    if kept {
        ok(
            git(&["remote", "set-url", "origin", url])?,
            "git remote set-url",
        )?;
    } else {
        ok(git(&["init", "-q"])?, "git init")?;
        ok(git(&["remote", "add", "origin", url])?, "git remote add")?;
    }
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
        git(&["checkout", "-q", "--force", "--detach", commit])?,
        "git checkout",
    )?;
    // What the last job built or left is gone, ignored files too (the cache links go, and are
    // made again for this job).
    ok(git(&["clean", "-q", "-ffdx"])?, "git clean")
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

/// Runs one leased job to the end, in `slot`, and reports it.
fn run_job(api: &Api, mut job: Value, slot: &Path, stop_now: &AtomicBool) -> Result<()> {
    // From the lease: only what the job names (HAL-2343). Taken out of it, so the values live
    // only in the runner's map, which wipes them when the job is done.
    let (secrets, unreadable) = take_secrets(&mut job);
    let id = job["id"]
        .as_str()
        .context("a job without an id")?
        .to_owned();
    let key = job["key"].as_str().unwrap_or(&id).to_owned();
    let run = &job["run"];
    let mut spec: JobSpec =
        serde_json::from_value(job["spec"].clone()).context("reading the job's spec")?;
    let beat_every = Duration::from_secs(job["heartbeat_every_secs"].as_u64().unwrap_or(15).max(1));
    // In hand from the lease on, so a stop the stream brings during the checkout is not missed.
    let control = Arc::new(Control {
        key: key.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        lost: AtomicBool::new(false),
    });
    api.jobs
        .lock()
        .expect("never poisoned")
        .insert(id.clone(), control.clone());
    let held = Held {
        api,
        id: id.clone(),
        control: control.clone(),
    };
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

    // A job in a container is kept from this machine by it: it gets a checkout of its own,
    // removed afterwards, never the slot's (whose `.git` the next job's git runs on here, and
    // which could be left planted). A job in this machine's shell can already do anything this
    // runner can, so it keeps the slot's checkout and its caches.
    let container = container_tool();
    let in_container = spec.image.is_some() && container.is_some();
    let (work, _scratch) = if in_container {
        let dir = data_dir()?.join("work").join(&id);
        let _ = std::fs::remove_dir_all(&dir);
        (dir.clone(), Some(Cleanup(dir)))
    } else {
        space::touch(slot)?;
        (slot.join("checkout"), None)
    };

    let send_lines = |lines: &mut Vec<String>| send_log(api, &id, lines);
    if !unreadable.is_empty() {
        // The job then fails for want of them; this says it was not the server's choice.
        send_lines(&mut vec![format!(
            "(lorx-runner: the lease carried {} in a form this runner can't read)",
            unreadable.join(", ")
        )]);
    }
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
    // What a review compares against (HAL-2212): the commit, and the run's base fetched beside
    // it. LORX_BASE is part of each step's cache key (a review that passed against one base is
    // never taken as passed against another); LORX_HEAD is not, as the files pin the commit.
    spec.env.insert("LORX_HEAD".into(), commit.to_owned());
    if let Some(base) = run["base"].as_str() {
        if let Err(e) = fetch_base(&work, token, base) {
            // Still set: a review then fails on the missing commit rather than passing as if
            // there were nothing to compare.
            send_lines(&mut vec![format!(
                "(lorx-runner: could not fetch the base commit {base}: {e:#})"
            )]);
        }
        spec.env.insert("LORX_BASE".into(), base.to_owned());
    } else {
        // Empty, not left out: a job inherits the runner's environment, and a runner started
        // inside another CI job (Lorx's own tests) or a shell that exported one would hand this
        // job someone else's base. `bit review --ci` reads empty as none.
        spec.env.insert("LORX_BASE".into(), String::new());
    }
    // A job in a container gets its caches as volumes (the engine's); one in this machine's
    // shell gets them linked from the slot.
    if !spec.cache.is_empty() && !in_container {
        match space::link_caches(slot, &work, &spec.cache) {
            Ok(notes) if !notes.is_empty() => send_lines(&mut notes.clone()),
            Ok(_) => {}
            Err(e) => send_lines(&mut vec![format!(
                "(lorx-runner: could not set up the cache directories: {e:#}; they start empty)"
            )]),
        }
    }

    // Stopped while its code was fetched: no step starts, and it is not ours to report.
    if control.lost.load(Ordering::Relaxed) {
        println!("  {key}: stopped before its first step");
        return Ok(());
    }
    // 2. The job, on its own thread; this one sends the log and keeps the lease.
    let cancel = control.cancel.clone();
    let cache = Some(Store::new(data_dir()?.join("cache")));
    // A container job's caches are volumes named after the repository (HAL-1739): every job
    // of it finds them again, whatever checkout it got. Their last use is noted here, and
    // volumes unused for a week go.
    let scope = run["repo"].as_str().map(str::to_owned);
    // A job with secrets mounts no cache volume (HAL-2344), so there is none to note.
    if in_container
        && spec.secrets.is_empty()
        && let (Some(tool), Some(image), Some(scope)) = (&container, &spec.image, &scope)
    {
        let names: Vec<String> = spec
            .cache
            .iter()
            .map(|d| lorx_actions::local::volume_name(scope, d, image))
            .collect();
        let dir = data_dir()?.join("volumes");
        if let Err(e) = space::note_volumes(&dir, &names) {
            send_lines(&mut vec![format!(
                "(lorx-runner: could not note the cache volumes: {e:#})"
            )]);
        }
        for gone in space::prune_volumes(&dir, tool, space::VOLUME_KEEP) {
            println!("  removed the cache volume {gone}, unused for a week");
        }
    }
    let runner = LocalRunner {
        root: work.clone(),
        cache,
        reuse: true,
        container,
        cancel: Some(cancel.clone()),
        // run_spec names the job `workflow:job` itself.
        workflow: None,
        cache_scope: scope,
        secrets,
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
    let mut lost_by_heartbeat = false;
    let result: JobResult = loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Event::StepStarted { step, .. }) => out.lines.push(format!("▶ {step}")),
            Ok(Event::StepCached { step, inputs, .. }) => out.lines.push(if inputs.is_empty() {
                format!("▶ {step}: skipped, it passed before with the same inputs")
            } else {
                format!(
                    "▶ {step}: skipped, it passed before with the same inputs ({})",
                    inputs.join(", ")
                )
            }),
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
                        lost_by_heartbeat = true;
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                Ok(res) => eprintln!("  heartbeat refused: {}", refusal(res)),
                Err(e) => eprintln!("  heartbeat failed: {e:#}"),
            }
        }
    };
    // Out of the stream's hands before the report: the server's news of it is no stop.
    held.release();
    let lost = lost_by_heartbeat || control.lost.load(Ordering::Relaxed);
    if !out.lines.is_empty() && !lost {
        send_lines(&mut out.lines);
    }
    let word = outcome_word(result.outcome);
    println!("  {key}: {word} in {:.1}s", result.seconds);
    if lost {
        return Ok(());
    }
    finish(word, serde_json::to_value(&result)?)
}

/// Removes a container job's own checkout when dropped.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The most a log call carries: well inside the server's 2 MB request limit.
const LOG_BATCH_LINES: usize = 1_000;
const LOG_BATCH_BYTES: usize = 1_000_000;
/// The server keeps this much of a line; sending more is waste.
const LOG_LINE_CHARS: usize = 8_192;
/// Lines waiting while the server can't be reached. Past it the oldest go, with a note.
const LOG_PENDING_MAX: usize = 20_000;

/// Takes a lease's `secrets` out of it: the values that are strings, and the names of any that
/// aren't.
fn take_secrets(job: &mut Value) -> (BTreeMap<String, Zeroizing<String>>, Vec<String>) {
    let mut values = BTreeMap::new();
    let mut unreadable = Vec::new();
    if let Some(Value::Object(map)) = job.get_mut("secrets").map(Value::take) {
        for (name, v) in map {
            match v {
                Value::String(s) => {
                    values.insert(name, Zeroizing::new(s));
                }
                _ => unreadable.push(name),
            }
        }
    }
    (values, unreadable)
}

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

/// How `run` takes jobs.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Run one job, then stop.
    pub once: bool,
    /// Stop once this long has passed with no job: a cloud runner's service then powers the
    /// machine off, so it costs nothing until Lorx starts it again.
    pub idle_exit: Option<Duration>,
    /// Jobs at once (at least one).
    pub slots: usize,
    /// What the kept checkouts and caches may take on disk.
    pub limits: space::Limits,
}

/// A quarter of this machine's cores, and no more than one per 8 GB of memory, at least one: a
/// build uses every core it is given (so more jobs than that mostly take turns), and two large
/// builds on a small machine end in the out-of-memory killer rather than sooner.
pub fn default_slots() -> usize {
    let by_cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 4);
    // To the nearest 8 GB: the kernel keeps some memory back, so a 16 GB machine reports a
    // little under 16 and would otherwise count as one.
    let by_memory = labels::memory_bytes().map_or(usize::MAX, |b| ((b + (1 << 32)) >> 33) as usize);
    by_cores.min(by_memory).max(1)
}

/// How many jobs at once, and how much disk: the `run` options `lorx-runner` and `bit runner`
/// share.
#[derive(Debug, Clone, clap::Args)]
pub struct Capacity {
    /// Jobs to run at once (default: a quarter of the cores, at most one per 8 GB of memory, at
    /// least one).
    #[arg(long)]
    pub slots: Option<usize>,
    /// The most the kept checkouts and caches may take on disk (500M, 30G, 1T); the least
    /// recently used go past it.
    #[arg(long, default_value = "50G", value_parser = space::parse_size)]
    pub disk_max: u64,
    /// Room to leave free on the disk: the least recently used checkouts and caches go to keep
    /// it.
    #[arg(long, default_value = "10G", value_parser = space::parse_size)]
    pub disk_min_free: u64,
}

impl Capacity {
    pub fn options(self, once: bool, idle_exit: Option<Duration>) -> RunOptions {
        RunOptions {
            once,
            idle_exit,
            slots: self.slots.unwrap_or_else(default_slots),
            limits: space::Limits {
                max_bytes: self.disk_max,
                min_free: self.disk_min_free,
            },
        }
    }
}

/// Tells the main loop a slot is free again when dropped: when its job ends, however it ends
/// (a panic included).
struct SlotDone {
    slot: usize,
    done: mpsc::Sender<usize>,
}

impl Drop for SlotDone {
    fn drop(&mut self) {
        let _ = self.done.send(self.slot);
    }
}

/// Free slots (the lowest last, so `pop` takes it and a quiet runner keeps reusing the same warm
/// one), and the slot directory each busy one is running in.
struct Slots {
    free: Vec<usize>,
    busy: HashMap<usize, PathBuf>,
}

impl Slots {
    fn release(&mut self, slot: usize) {
        self.busy.remove(&slot);
        self.free.push(slot);
        self.free.sort_unstable_by(|a, b| b.cmp(a));
    }

    fn busy_dirs(&self) -> HashSet<PathBuf> {
        self.busy.values().cloned().collect()
    }
}

/// Holds `GET /runner/stream` open for as long as the runner runs, stopping each job the server
/// says to stop (HAL-2181). It reconnects after a drop, waiting longer each time it fails, and
/// gives up quietly on a server without the endpoint: heartbeats then carry the same news.
fn listen(api: &Api) {
    // Keepalives come every 15 s; this long with nothing read, the connection is gone.
    let Ok(http) = reqwest::blocking::Client::builder()
        .user_agent(format!("lorx-runner/{}", identity().version))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .build()
    else {
        return;
    };
    let mut backoff = Duration::from_secs(1);
    loop {
        let res = http
            .get(format!("{}/api/v1/runner/stream", api.config.host))
            .bearer_auth(&api.config.credential)
            .header("accept", "text/event-stream")
            .send();
        match res {
            Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND => return,
            // Removed or not yet trusted: leasing says why, and stops the runner.
            Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => return,
            Ok(r) if r.status().is_success() => {
                let opened = Instant::now();
                follow(api, r);
                // Only a stream that lasted counts as working: one closed at once (a proxy, a
                // server stopping) is tried again ever more slowly.
                if opened.elapsed() >= Duration::from_secs(30) {
                    backoff = Duration::from_secs(1);
                }
            }
            Ok(_) | Err(_) => {}
        }
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

/// Reads one stream to its end: each `cancel` stops the job it names, if this runner holds it.
fn follow(api: &Api, res: reqwest::blocking::Response) {
    use std::io::BufRead;
    let mut event = String::new();
    let mut data = String::new();
    for line in std::io::BufReader::new(res).lines() {
        let Ok(line) = line else { return };
        if let Some(v) = line.strip_prefix("event:") {
            event = v.trim().to_owned();
        } else if let Some(v) = line.strip_prefix("data:") {
            data.push_str(v.trim_start());
        } else if line.is_empty() {
            if event == "cancel"
                && let Ok(v) = serde_json::from_str::<Value>(&data)
                && let Some(job) = v["job"].as_str()
            {
                let control = api.jobs.lock().expect("never poisoned").get(job).cloned();
                if let Some(c) = control {
                    let why = match v["reason"].as_str() {
                        Some("given_away") => "given to another runner",
                        Some("finished") => "finished on the server",
                        Some("gone") => "no longer this runner's on the server",
                        _ => "cancelled on the server",
                    };
                    println!("  {}: {why}, stopping it", c.key);
                    c.lost.store(true, Ordering::Relaxed);
                    c.cancel.store(true, Ordering::Relaxed);
                }
            }
            event.clear();
            data.clear();
        }
    }
}

/// Takes jobs until Ctrl-C, or (`once`) after one job, or (`idle_exit`) once that long has
/// passed with no job running or offered.
pub fn run(opts: RunOptions) -> Result<()> {
    let config = load_config()?;
    let api = Arc::new(Api {
        http: client()?,
        config,
        jobs: Default::default(),
    });
    std::thread::spawn({
        let api = api.clone();
        move || listen(&api)
    });
    let data = data_dir()?;
    std::fs::create_dir_all(&data)?;
    // One runner per data directory: the slots' checkouts are this process's alone.
    let lock = std::fs::File::create(data.join("runner.lock"))?;
    if lock.try_lock().is_err() {
        bail!(
            "another runner is using {} (set LORX_RUNNER_DATA to give this one its own)",
            data.display()
        );
    }
    // Where jobs ran before slots: nothing there is used any more.
    let _ = std::fs::remove_dir_all(data.join("work"));
    let slot_count = if opts.once { 1 } else { opts.slots.max(1) };
    // First Ctrl-C: finish the jobs in hand, take no more. Second: stop now.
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
                            "Finishing the jobs in hand, then stopping (Ctrl-C again to stop now)."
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
        "{} is taking jobs from {} (labels: {}), up to {slot_count} at a time. Ctrl-C to stop.",
        api.config.name,
        api.config.host,
        api.config.labels.join(", ")
    );
    if let Some(d) = opts.idle_exit {
        println!("It stops after {} with no job.", say_duration(d));
    }
    // A mark from an earlier idle stop is not about this run.
    let _ = std::fs::remove_file(data.join("idle-exited"));
    // The build directory every job shares, outside the slots (HAL-2361).
    let shared = space::shared_build_dirs(&data);
    let make_room = |busy: &HashSet<PathBuf>| {
        for line in space::make_room(&data, busy, opts.limits, &shared) {
            println!("{line}");
        }
    };
    make_room(&HashSet::new());

    let (done_tx, done_rx) = mpsc::channel::<usize>();
    let mut slots = Slots {
        free: (0..slot_count).rev().collect(),
        busy: HashMap::new(),
    };
    let mut taken = 0usize;
    let mut backoff = Duration::from_secs(1);
    let mut idle_since = Instant::now();
    loop {
        // Jobs that ended free their slots, and room is made for what comes next.
        let mut ended = false;
        while let Ok(slot) = done_rx.try_recv() {
            slots.release(slot);
            ended = true;
        }
        if ended {
            idle_since = Instant::now();
            make_room(&slots.busy_dirs());
        }
        let stopping = presses.load(Ordering::Relaxed) > 0
            || stop_now.load(Ordering::Relaxed)
            || (opts.once && taken > 0);
        if stopping || slots.free.is_empty() {
            if slots.busy.is_empty() {
                return Ok(());
            }
            // Wait for a job to end, keeping an eye on Ctrl-C meanwhile.
            if let Ok(slot) = done_rx.recv_timeout(Duration::from_millis(250)) {
                slots.release(slot);
                idle_since = Instant::now();
                make_room(&slots.busy_dirs());
            }
            continue;
        }
        if let Some(d) = opts.idle_exit
            && slots.busy.is_empty()
            && idle_since.elapsed() >= d
        {
            println!("No job for {}: stopping.", say_duration(d));
            // Tells what runs this (a cloud machine's service) that it stopped for want of
            // work, so the machine can power off; any other stop leaves no mark.
            std::fs::write(data.join("idle-exited"), format!("{}\n", chrono_free_now()))?;
            return Ok(());
        }
        // Never wait past the idle deadline; and with jobs running, not so long that a slot
        // freed meanwhile sits unused.
        let wait = if !slots.busy.is_empty() {
            Duration::from_secs(5)
        } else {
            opts.idle_exit.map_or(Duration::from_secs(30), |d| {
                d.saturating_sub(idle_since.elapsed())
                    .max(Duration::from_secs(1))
            })
        };
        match api.lease(wait) {
            Ok(Some(job)) => {
                backoff = Duration::from_secs(1);
                taken += 1;
                let slot = slots.free.pop().expect("a free slot was checked for");
                let repo = job["run"]["repo"].as_str().unwrap_or("unknown").to_owned();
                let dir = space::slot_dir(&data, &repo, slot);
                slots.busy.insert(slot, dir.clone());
                let api = api.clone();
                let stop_now = stop_now.clone();
                let done = SlotDone {
                    slot,
                    done: done_tx.clone(),
                };
                std::thread::spawn(move || {
                    let _done = done;
                    if let Err(e) = run_job(&api, job, &dir, &stop_now) {
                        eprintln!("  job failed to report: {e:#}");
                    }
                });
            }
            Ok(None) => {}
            Err(e) => {
                let msg = format!("{e:#}");
                eprintln!("  {msg}");
                if msg.contains("invalid_runner_credential") {
                    // The jobs in hand can't report either: the server has given them back.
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
        labels::cap_labels(labels::offered_labels(&c.labels)).join(", ")
    );
    if service::installed() {
        println!("Background service: installed");
    }
    Ok(())
}

/// Options for [`install`].
#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub host: String,
    /// The one-time token. `None` is allowed when this machine is already registered, so a
    /// failed `--service` setup can be retried without another token.
    pub token: Option<String>,
    pub name: Option<String>,
    pub labels: Vec<String>,
    /// Write and start a user-level background service after registering.
    pub service: bool,
}

/// Registers this machine and, when asked, installs and starts the background service.
pub fn install(opts: InstallOptions) -> Result<()> {
    let token = opts
        .token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let already = config_path()?.exists();
    match (token, already) {
        (Some(token), true) => {
            if let Ok(old) = load_config() {
                println!(
                    "This machine is already registered as {} ({}); the new token replaces the local registration. Remove the old runner in Settings if it should disappear from the list.",
                    old.name, old.id
                );
            } else {
                println!(
                    "This machine is already registered; the new token replaces that registration."
                );
            }
            register(&opts.host, token, opts.name, opts.labels)?;
        }
        (Some(token), false) => {
            register(&opts.host, token, opts.name, opts.labels)?;
        }
        (None, true) => {
            println!("Using the existing registration.");
        }
        (None, false) => {
            bail!(
                "a registration token is required: {} install --token lorx_rr_…",
                identity().command
            );
        }
    }
    if opts.service {
        let spec = service::ServiceSpec::current(&identity().command)?;
        match service::install(&spec) {
            Ok(path) => println!("Service file: {}", path.display()),
            Err(e) => {
                eprintln!(
                    "This machine is registered, but the background service could not be started: {e:#}"
                );
                eprintln!("Start it now with: {} run", identity().command);
                eprintln!(
                    "Or retry the service without a new token: {} install --service",
                    identity().command
                );
                return Err(e);
            }
        }
    } else {
        println!(
            "Keep it running in the background with: {} install --service",
            identity().command
        );
        println!("Or start it now with: {} run", identity().command);
    }
    status()
}

/// Stops and removes the background service if it is installed, and deletes the local
/// registration. The runner still appears on the server until it is removed in Settings.
pub fn unregister() -> Result<()> {
    let service_removed = service::uninstall()?;
    if service_removed {
        println!("Stopped and removed the runner service.");
    } else {
        println!("No runner service was installed.");
    }
    let path = config_path()?;
    match load_config() {
        Ok(c) => {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
            println!(
                "Removed the local registration for {} ({}) on {}.",
                c.name, c.id, c.host
            );
            println!(
                "Remove it on the server from Settings → Runners if it should stop appearing there."
            );
        }
        Err(_) if !path.exists() => {
            println!(
                "This machine was not registered ({} is missing).",
                path.display()
            );
        }
        Err(e) => {
            // Unreadable leftover: still try to delete it so the machine is clean.
            let _ = std::fs::remove_file(&path);
            println!("Removed {} (it could not be read: {e:#}).", path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_host_allows_https_and_loopback_http() {
        assert_eq!(
            check_host("https://git.lorx.space/").unwrap(),
            "https://git.lorx.space"
        );
        assert_eq!(
            check_host("http://127.0.0.1:4040").unwrap(),
            "http://127.0.0.1:4040"
        );
        assert_eq!(
            check_host("http://localhost:4040").unwrap(),
            "http://localhost:4040"
        );
        let err = check_host("http://example.com").unwrap_err().to_string();
        assert!(err.contains("plain http"), "{err}");
    }

    /// HAL-2344: a lease's secrets are taken out of it, not copied, and one that is not a string
    /// is named rather than dropped.
    #[test]
    fn secrets_are_taken_from_the_lease_and_odd_ones_named() {
        let mut job = json!({
            "id": "j",
            "secrets": {"TOKEN": "tok-1234", "ODD": 7, "NULL": null},
        });
        let (values, mut unreadable) = take_secrets(&mut job);
        assert_eq!(values.len(), 1);
        assert_eq!(values["TOKEN"].as_str(), "tok-1234");
        unreadable.sort();
        assert_eq!(unreadable, ["NULL", "ODD"]);
        assert!(
            job["secrets"].is_null(),
            "the lease still holds them: {job}"
        );
        assert_eq!(job["id"], "j");
        // A lease without secrets.
        let (values, unreadable) = take_secrets(&mut json!({"id": "j"}));
        assert!(values.is_empty() && unreadable.is_empty());
    }

    fn sh_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// HAL-5688 (run #80): a kept checkout's base was found, then pruned by gc before the review
    /// read it, because no ref held it. gc must never take the base from under a job.
    #[test]
    fn a_kept_checkouts_base_outlives_gc() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = tmp.path().join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        sh_git(&origin, &["init", "-q", "-b", "main"]);
        let mut commits = Vec::new();
        for i in 0..4 {
            std::fs::write(origin.join("f"), format!("{i}\n")).unwrap();
            sh_git(&origin, &["add", "f"]);
            sh_git(&origin, &["commit", "-q", "-m", &format!("c{i}")]);
            commits.push(sh_git(&origin, &["rev-parse", "HEAD"]));
        }
        let url = format!("file://{}", origin.display());
        let work = tmp.path().join("checkout");

        // An earlier job brings the base in; a later one, on a newer commit, reuses the
        // checkout and finds it already there.
        checkout(&work, &url, "t", &commits[1]).unwrap();
        fetch_base(&work, "t", &commits[0]).unwrap();
        checkout(&work, &url, "t", &commits[3]).unwrap();
        fetch_base(&work, "t", &commits[0]).unwrap();

        // Weeks later, as for run #80's base (27 days old): gc prunes what is older than its
        // window and held by no ref. Backdated, since gc keeps whatever is from this second.
        age_objects(
            &work.join(".git/objects"),
            Duration::from_secs(30 * 24 * 3600),
        );
        sh_git(
            &work,
            &[
                "-c",
                "gc.pruneExpire=now",
                "-c",
                "gc.reflogExpireUnreachable=now",
                "gc",
                "-q",
            ],
        );
        let base = format!("{}^{{commit}}", commits[0]);
        let still = git_in(&work, "t", &["cat-file", "-e", &base]).unwrap();
        assert!(still.status.success(), "gc pruned the job's base");
        assert_eq!(sh_git(&work, &["rev-parse", BASE_REF]), commits[0]);
    }

    fn age_objects(dir: &Path, by: Duration) {
        let then = std::time::SystemTime::now() - by;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                age_objects(&path, by);
            } else {
                // The owner may set a file's times through any handle, read-only ones included.
                let f = std::fs::File::open(&path).unwrap();
                f.set_modified(then).unwrap();
            }
        }
    }

    /// A fetch's automatic gc finishes before the fetch returns: a detached one pruned run #80's
    /// base while its review was starting (HAL-5688).
    #[test]
    fn the_runners_git_never_leaves_gc_running_in_the_background() {
        let tmp = tempfile::tempdir().unwrap();
        sh_git(tmp.path(), &["init", "-q"]);
        let out = git_in(tmp.path(), "t", &["config", "--get", "gc.autoDetach"]).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "false");
    }
}
