//! Cloud runners that cost only when used (HAL-1707). A pool is a set of stopped cloud machines,
//! each a runner (named as its machine) that powers itself off after some idle time
//! (`bit runner run --idle-exit`). This looks for work no runner has taken: jobs of the pool's
//! owner that have waited past `start_after_secs`. A job queued in the owner's repositories wakes
//! it for the moment that job has waited long enough (HAL-2079), a boot wakes it when the boot is
//! due to be judged, and it also looks every 30 s in case it missed something. A job starts a machine
//! only if that machine's runner could lease it (not draining, serving the job's repository,
//! with the labels it asks for) and no runner that could is already up.
//!
//! Machines register themselves (HAL-1714). One with no runner yet could take any of the
//! owner's jobs whose labels the pool offers; before starting it, this mints a one-time
//! registration token for the owner and writes it into the machine's metadata, where its boot
//! script (deploy/gcp/runner/startup.sh) redeems it. Once its runner exists, or the token has
//! expired, the token is taken back out.
//!
//! What keeps it from costing money for nothing:
//! - a job starts a machine at most once per attempt: if the machine boots and still does not
//!   take it, something is wrong that another start would not fix;
//! - a machine whose start led nowhere (its runner never checked in) is left alone for a while
//!   that doubles each time, from 5 minutes to 6 hours;
//! - jobs that have waited longer than `max_wait_secs` start nothing;
//! - all of that is kept on disk, so a restarted server does not forget it;
//! - each machine is created with a hard run-time limit (deploy/gcp/runner/create.sh), so even
//!   a runner that never idles out is stopped.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use lorx_db::{Runner, RunnerScope, WaitingJob};
use serde::{Deserialize, Serialize};

use lorx_core::Actor;
use lorx_db::NewAuditEvent;

use crate::{
    api::runners::REGISTRATION_TTL,
    auth::tokens::{SecretKind, new_secret, sha256_hex},
    config::{GcePoolConfig, RunnerPoolConfig},
    state::AppState,
};

/// How often waiting work is looked for with nothing to wake it sooner.
const BACKSTOP: Duration = Duration::from_secs(30);
/// How soon a look is tried again while a machine waits to be stopped or holds a token.
const STOP_RETRY: Duration = Duration::from_secs(5);
/// The first wait after a start that led nowhere; it doubles each time, up to `BACKOFF_MAX`.
const BACKOFF_FIRST: chrono::Duration = chrono::Duration::minutes(5);
const BACKOFF_MAX: chrono::Duration = chrono::Duration::hours(6);
/// What `Gce::status` answers for a machine that does not exist (Compute Engine's 404).
const NOT_FOUND: &str = "NOT_FOUND";
/// A runner seen this recently is up.
const ONLINE: chrono::Duration = chrono::Duration::seconds(60);

/// What a pool remembers between looks, and across restarts (`<data_dir>/runner-pools/`).
#[derive(Default, Serialize, Deserialize)]
struct Memory {
    /// Machines started, and when, until their boot is judged.
    started: HashMap<String, DateTime<Utc>>,
    /// Jobs that have started a machine.
    served: HashMap<String, Served>,
    /// Machines whose starts led nowhere: how many in a row, and until when to leave them.
    backoff: HashMap<String, (u32, DateTime<Utc>)>,
    /// Machines to stop, kept until they are: a failed stop is tried again next time.
    #[serde(default)]
    pending_stop: HashSet<String>,
    /// Machines given a registration token in their metadata (HAL-1714), and when: the token is
    /// taken back out once the machine's runner has registered, or once it has expired.
    #[serde(default)]
    seeded: HashMap<String, DateTime<Utc>>,
}

/// A job that started a machine: the same job, queued the same way, starts no other.
#[derive(Serialize, Deserialize)]
struct Served {
    /// The attempt it was on, and when it was queued: a requeue raises one and a rerun resets
    /// the other, and either may start a machine again.
    attempt: i32,
    queued_at: DateTime<Utc>,
    machine: String,
    at: DateTime<Utc>,
}

impl Memory {
    fn path(state: &AppState, pool: &str) -> std::path::PathBuf {
        state
            .config
            .data_dir
            .join("runner-pools")
            .join(format!("{pool}.json"))
    }

    fn load(state: &AppState, pool: &str) -> Memory {
        std::fs::read(Self::path(state, pool))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self, state: &AppState, pool: &str) -> Result<()> {
        let path = Self::path(state, pool);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Leaves `machine` alone for a while that doubles with each failure in a row, from
    /// `BACKOFF_FIRST` to `BACKOFF_MAX`; answers how long.
    fn back_off(&mut self, machine: &str, now: DateTime<Utc>) -> chrono::Duration {
        let n = self.backoff.get(machine).map_or(0, |(n, _)| *n) + 1;
        let wait = (BACKOFF_FIRST * 2i32.pow(n.min(8) - 1)).min(BACKOFF_MAX);
        self.backoff.insert(machine.to_owned(), (n, now + wait));
        wait
    }

    /// Whether `machine` already holds a registration token that a boot started now could still
    /// redeem (it outlives the boot): it is started with that one rather than handed another.
    fn holds_token(&self, machine: &str, boot: chrono::Duration, now: DateTime<Utc>) -> bool {
        self.seeded
            .get(machine)
            .is_some_and(|at| now - *at + boot < REGISTRATION_TTL)
    }

    /// Whether `job` already started a machine, as it is queued now.
    fn has_served(&self, job: &WaitingJob) -> bool {
        self.served
            .get(&job.id)
            .is_some_and(|s| s.attempt >= job.attempt && s.queued_at == job.queued_at)
    }

    /// Judges the boots that are done, given whether each machine's runner started a job since
    /// its boot began (`took`). One that did worked. Otherwise the machine waits longer each time
    /// before it is started again, the jobs it was started for may try other machines, and it
    /// is marked to be stopped (it may be up, billing, doing nothing).
    fn judge_boots(
        &mut self,
        pool: &str,
        due: &[(String, DateTime<Utc>)],
        took: &HashMap<String, bool>,
        now: DateTime<Utc>,
    ) {
        for (machine, _) in due {
            self.started.remove(machine);
            if took.get(machine).copied().unwrap_or(false) {
                self.backoff.remove(machine);
                continue;
            }
            let wait = self.back_off(machine, now);
            let n = self.backoff.get(machine).map_or(0, |(n, _)| *n);
            self.served.retain(|_, s| s.machine != *machine);
            self.pending_stop.insert(machine.clone());
            tracing::warn!(pool, %machine, times = n, minutes = wait.num_minutes(), "a runner machine was started but took no work: stopping it, and leaving it alone for a while");
        }
    }
}

/// Starts one background task per configured pool.
pub fn spawn(state: AppState) {
    for pool in state.config.runner_pools.clone() {
        let state = state.clone();
        tokio::spawn(async move {
            let mut gce = Gce::new(pool.gce.clone());
            let mut memory = Memory::load(&state, &pool.name);
            tracing::info!(pool = %pool.name, machines = pool.gce.instances.len(), "runner pool watching for waiting jobs");
            // Subscribed before the first look, so a job queued meanwhile still wakes it.
            let mut events = state.live.subscribe();
            // When to look next: each a moment some job will have waited long enough.
            let mut wakes: std::collections::BTreeSet<tokio::time::Instant> = Default::default();
            // The first look at once: jobs may be waiting from before a restart. One queued just
            // before it, not yet waited long enough, is looked at again once it has.
            let mut next = tokio::time::Instant::now();
            wakes.insert(
                next + Duration::from_secs(pool.start_after_secs) + Duration::from_millis(50),
            );
            loop {
                tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    () = tokio::time::sleep_until(next) => {}
                    e = events.recv() => {
                        match e {
                            Ok(live) => {
                                if let Some(at) = wake_for(&pool, &live) {
                                    wakes.insert(at);
                                    next = next.min(at);
                                }
                                continue;
                            }
                            // Fell behind: what it missed may have been a job. Look now.
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                tokio::select! {
                                    () = state.shutdown.cancelled() => return,
                                    () = tokio::time::sleep_until(next) => {}
                                }
                            }
                        }
                    }
                }
                let now = tokio::time::Instant::now();
                wakes.retain(|at| *at > now);
                let looked = tick(&state, &pool, &mut gce, &mut memory).await;
                if let Err(e) = &looked {
                    tracing::warn!(pool = %pool.name, error = %format!("{e:#}"), "runner pool check failed");
                }
                if let Err(e) = memory.save(&state, &pool.name) {
                    tracing::warn!(pool = %pool.name, error = %format!("{e:#}"), "saving the runner pool's memory failed");
                }
                next = match looked {
                    // Work still waits for a machine: looked at again soon.
                    Ok(true) => next_look(&pool, &memory, &wakes)
                        .min(tokio::time::Instant::now() + STOP_RETRY),
                    Ok(false) => next_look(&pool, &memory, &wakes),
                    // A look that failed (the owner gone, the database down) is tried again in
                    // a few seconds: not at once, even with a boot overdue, and not as late as
                    // the backstop, since the wake it answered is spent.
                    Err(_) => tokio::time::Instant::now() + STOP_RETRY,
                };
            }
        });
    }
}

/// When a `job_queued` for the pool's owner will have waited long enough to start a machine:
/// `start_after_secs` from now, and a moment more so it is past the line. Nothing for other
/// events or other accounts' jobs.
fn wake_for(pool: &RunnerPoolConfig, live: &crate::live::Live) -> Option<tokio::time::Instant> {
    let lorx_core::Event::JobQueued { repo, .. } = &live.event else {
        return None;
    };
    (repo.owner == pool.owner).then(|| {
        tokio::time::Instant::now()
            + Duration::from_secs(pool.start_after_secs)
            + Duration::from_millis(50)
    })
}

/// When to look next after a look: the earliest of a job that will have waited long enough, a
/// boot due to be judged, a stop to retry or a token to take back, and the backstop.
fn next_look(
    pool: &RunnerPoolConfig,
    memory: &Memory,
    wakes: &std::collections::BTreeSet<tokio::time::Instant>,
) -> tokio::time::Instant {
    let now = tokio::time::Instant::now();
    let mut next = now + BACKSTOP;
    if let Some(at) = wakes.first() {
        next = next.min(*at);
    }
    let boot = chrono::Duration::seconds(pool.boot_secs as i64);
    let utc_now = Utc::now();
    for started in memory.started.values() {
        let due = (*started + boot - utc_now).to_std().unwrap_or_default();
        next = next.min(now + due + Duration::from_millis(50));
    }
    // A machine waiting to be stopped, or holding a registration token its runner may now have
    // spent (to be taken back out of its metadata): looked at again soon, as before HAL-2079.
    // A machine coming out of its backoff may be the one a waiting job needs.
    for (_, until) in memory.backoff.values() {
        if let Ok(due) = (*until - utc_now).to_std() {
            next = next.min(now + due + Duration::from_millis(50));
        }
    }
    if !memory.pending_stop.is_empty() || !memory.seeded.is_empty() {
        next = next.min(now + STOP_RETRY);
    }
    next
}

/// Whether `runner` would lease `job`.
fn can_take(runner: &Runner, job: &WaitingJob) -> bool {
    let serves = match &runner.scope {
        RunnerScope::Account { .. } => true,
        RunnerScope::Repo { repo_id, .. } => *repo_id == job.repo_id,
    };
    serves && !runner.draining && job.labels.iter().all(|l| runner.labels.contains(l))
}

/// Whether a pool machine with no runner yet could take `job` once it registers: it registers
/// for the pool's owner (every repository of theirs) with the pool's labels.
fn offers(pool: &RunnerPoolConfig, job: &WaitingJob) -> bool {
    job.labels.iter().all(|l| pool.labels.contains(l))
}

fn online(runner: &Runner) -> bool {
    runner.last_seen_at.is_some_and(|t| Utc::now() - t < ONLINE)
}

/// One look: which stopped machines the waiting jobs need, and start them. Whether a job that
/// one of the pool's machines could serve is still waiting with none started for it (a machine
/// still on its way down, a runner about to go offline, a lookup that failed): then the next
/// look comes soon, as it always did before HAL-2079.
async fn tick(
    state: &AppState,
    pool: &RunnerPoolConfig,
    gce: &mut Gce,
    memory: &mut Memory,
) -> Result<bool> {
    let Some(owner) = state.store.user_by_username(&pool.owner).await? else {
        bail!("the pool's owner {:?} has no account here", pool.owner);
    };
    let now = Utc::now();
    let max_wait = chrono::Duration::from_std(Duration::from_secs(pool.max_wait_secs))?;
    memory.served.retain(|_, s| now - s.at < max_wait);
    memory
        .backoff
        .retain(|_, (_, until)| now - *until < BACKOFF_MAX);
    // The owner's runners: the pool's machines' (by name), and any other that could take a job.
    let runners = state.store.runners_of_owner(&owner.id).await?;
    unseed(pool, gce, memory, &runners, now).await;

    let machines: HashMap<&str, &Runner> = pool
        .gce
        .instances
        .iter()
        .filter_map(|m| Some((m.as_str(), runners.iter().find(|r| r.name == *m)?)))
        .collect();
    let from = now - max_wait;
    let to = now - chrono::Duration::seconds(pool.start_after_secs as i64);
    // Every job waiting in the window, oldest first (a page at a time, so none hides another).
    let mut waiting: Vec<WaitingJob> = Vec::new();
    let mut after: Option<(DateTime<Utc>, String)> = None;
    for _ in 0..50 {
        let page = state
            .store
            .waiting_jobs(&owner.id, from, to, after.as_ref(), 200)
            .await?;
        let Some(last) = page.last() else { break };
        after = Some((last.queued_at, last.id.clone()));
        let full = page.len() == 200;
        waiting.extend(page);
        if !full {
            break;
        }
    }
    // Judge the boots that are done: did the machine's runner start a job since its boot began?
    let boot = chrono::Duration::seconds(pool.boot_secs as i64);
    let due: Vec<(String, DateTime<Utc>)> = memory
        .started
        .iter()
        .filter(|(_, at)| now - **at >= boot)
        .map(|(m, at)| (m.clone(), *at))
        .collect();
    let mut took: HashMap<String, bool> = HashMap::new();
    for (machine, at) in &due {
        let did = match runners.iter().find(|r| r.name == *machine) {
            Some(r) => {
                r.job_id.is_some() || state.store.runner_started_job_since(&r.id, *at).await?
            }
            None => false,
        };
        took.insert(machine.clone(), did);
    }
    memory.judge_boots(&pool.name, &due, &took, now);
    stop_pending(state, pool, gce, memory, &owner.id).await?;
    let usable = |m: &str, job: &WaitingJob| {
        !memory.started.contains_key(m)
            && !memory.pending_stop.contains(m)
            && memory.backoff.get(m).is_none_or(|(_, until)| *until <= now)
            && match machines.get(m) {
                Some(r) => can_take(r, job) && !online(r),
                // No runner yet: started, it registers itself (HAL-1714).
                None => offers(pool, job),
            }
    };
    // Each waiting job that needs a machine, with the stopped machines that could serve it.
    let mut want: Vec<(WaitingJob, Vec<String>)> = Vec::new();
    let mut covered: HashSet<String> = HashSet::new();
    for job in &waiting {
        if memory.has_served(job) {
            continue;
        }
        // A runner that is up and could take it will: nothing to start.
        if runners
            .iter()
            .any(|r| online(r) && r.job_id.is_none() && can_take(r, job))
        {
            continue;
        }
        let candidates: Vec<String> = pool
            .gce
            .instances
            .iter()
            .filter(|m| usable(m, job))
            .cloned()
            .collect();
        if !candidates.is_empty() {
            covered.extend(candidates.iter().cloned());
            want.push((job.clone(), candidates));
            // Enough once every machine that could start is wanted by some job.
            if covered.len() >= pool.gce.instances.len() {
                break;
            }
        }
    }
    // Each job gets the first of its machines that starts. One machine's trouble (gone, quota)
    // is logged, and the next is tried.
    let mut tried: HashSet<String> = HashSet::new();
    for (job, candidates) in want {
        for machine in candidates {
            if memory.started.contains_key(&machine) || !tried.insert(machine.clone()) {
                continue;
            }
            match gce.status(&machine).await {
                Ok(s) if s == "TERMINATED" => {
                    // A machine with no runner gets a registration token first, which its boot
                    // script redeems: nobody registers Lorx's own machines by hand (HAL-1714).
                    if !machines.contains_key(machine.as_str())
                        && !memory.holds_token(&machine, boot, Utc::now())
                        && let Err(e) = seed(state, pool, gce, memory, &owner.id, &machine).await
                    {
                        // Left alone for a while, as after a boot that led nowhere: a failure
                        // here (a missing permission, say) would otherwise be retried every tick.
                        let wait = memory.back_off(&machine, Utc::now());
                        tracing::warn!(pool = %pool.name, %machine, minutes = wait.num_minutes(), error = %format!("{e:#}"), "giving a runner machine its registration token failed: leaving it alone for a while");
                        continue;
                    }
                    match gce.start(&machine).await {
                        Ok(()) => {
                            tracing::info!(pool = %pool.name, %machine, job = %job.id, "started a runner machine for a waiting job");
                            memory.started.insert(machine.clone(), Utc::now());
                            memory.served.insert(
                                job.id.clone(),
                                Served {
                                    attempt: job.attempt,
                                    queued_at: job.queued_at,
                                    machine,
                                    at: Utc::now(),
                                },
                            );
                            break;
                        }
                        // Left alone for a while, as after a failed seed: retried every tick, a
                        // start Compute Engine refuses would otherwise never stop being asked for.
                        Err(e) => {
                            let wait = memory.back_off(&machine, Utc::now());
                            tracing::warn!(pool = %pool.name, %machine, minutes = wait.num_minutes(), error = %format!("{e:#}"), "starting a runner machine failed: leaving it alone for a while");
                        }
                    }
                }
                // Running, or on its way up or down: not one to start now.
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(pool = %pool.name, %machine, error = %format!("{e:#}"), "looking up a runner machine failed");
                }
            }
        }
    }
    Ok(waiting.iter().any(|job| {
        !memory.has_served(job)
            && pool
                .gce
                .instances
                .iter()
                .any(|m| match machines.get(m.as_str()) {
                    Some(r) => can_take(r, job),
                    None => offers(pool, job),
                })
    }))
}

/// The instance metadata a machine's boot script reads to register itself (deploy/gcp/runner/
/// startup.sh): a one-time `lorx_rr_` token, the host to register with, and the labels to offer.
pub const META_TOKEN: &str = "lorx-registration-token";
pub const META_HOST: &str = "lorx-host";
pub const META_LABELS: &str = "lorx-runner-labels";

/// Gives a machine with no runner what it needs to register itself when it boots: a one-time
/// registration token for the pool's owner (every repository of theirs, as the account's
/// Settings → Runners would issue), written into the instance's metadata. It is the server's
/// own act, so no step-up; it is audited as the system.
async fn seed(
    state: &AppState,
    pool: &RunnerPoolConfig,
    gce: &mut Gce,
    memory: &mut Memory,
    owner_id: &str,
    machine: &str,
) -> Result<()> {
    let token = new_secret(SecretKind::RunnerRegistration);
    // The metadata first: a write that fails (no permission, the machine gone) mints nothing.
    // A token in the metadata that is not yet recorded is refused if a boot races ahead, and that
    // boot is then judged like any that took no work.
    gce.set_metadata(
        machine,
        &[
            (META_TOKEN, Some(token.clone())),
            (META_HOST, Some(state.config.public_base())),
            (META_LABELS, Some(pool.labels.join(","))),
        ],
    )
    .await?;
    let scope = RunnerScope::Account {
        owner_id: owner_id.to_owned(),
    };
    state
        .store
        .create_runner_registration(
            &scope,
            owner_id,
            &sha256_hex(&token),
            Utc::now() + REGISTRATION_TTL,
        )
        .await?;
    memory.seeded.insert(machine.to_owned(), Utc::now());
    if let Err(e) = state
        .store
        .record_audit(NewAuditEvent {
            actor: Actor::System,
            action: "runner.registration_token",
            subject_user_id: Some(owner_id),
            ip: None,
            user_agent: None,
            request_id: "runner-pool",
            details: serde_json::json!({ "pool": pool.name, "machine": machine }),
        })
        .await
    {
        tracing::error!(error = ?e, %machine, "could not record an audit event for a pool machine's registration token");
    }
    tracing::info!(pool = %pool.name, %machine, "gave a runner machine a registration token for its first boot");
    Ok(())
}

/// Takes a registration token back out of a machine's metadata once its runner has registered
/// (the token is spent) or the token has expired. A failure is tried again next time.
async fn unseed(
    pool: &RunnerPoolConfig,
    gce: &mut Gce,
    memory: &mut Memory,
    runners: &[Runner],
    now: DateTime<Utc>,
) {
    for (machine, at) in memory.seeded.clone() {
        // Taken out of the pool: no longer this pool's to tidy.
        if !pool.gce.instances.contains(&machine) {
            memory.seeded.remove(&machine);
            continue;
        }
        let registered = runners.iter().any(|r| r.name == machine);
        if !registered && now - at < REGISTRATION_TTL {
            continue;
        }
        match gce.set_metadata(&machine, &[(META_TOKEN, None)]).await {
            Ok(()) => {
                memory.seeded.remove(&machine);
                tracing::info!(pool = %pool.name, %machine, registered, "took a runner machine's registration token out of its metadata");
            }
            // The machine is gone: nothing left to take the token out of.
            Err(_) if gce.status(&machine).await.is_ok_and(|s| s == NOT_FOUND) => {
                memory.seeded.remove(&machine);
            }
            Err(e) => {
                tracing::warn!(pool = %pool.name, %machine, error = %format!("{e:#}"), "removing a runner machine's registration token failed: trying again");
            }
        }
    }
}

/// Stops the machines marked to be stopped, unless their runner turned out to be working after
/// all (it is looked at afresh, just before). A stop that fails is tried again next time.
async fn stop_pending(
    state: &AppState,
    pool: &RunnerPoolConfig,
    gce: &mut Gce,
    memory: &mut Memory,
    owner_id: &str,
) -> Result<()> {
    if memory.pending_stop.is_empty() {
        return Ok(());
    }
    let runners = state.store.runners_of_owner(owner_id).await?;
    for machine in memory.pending_stop.clone() {
        if runners
            .iter()
            .any(|r| r.name == machine && (r.job_id.is_some() || online(r)))
        {
            // Up and taking work (or about to): leave it; it stops itself when idle.
            memory.pending_stop.remove(&machine);
            continue;
        }
        match gce.status(&machine).await {
            // Stopped already, or gone: nothing to stop.
            Ok(s) if s == "TERMINATED" || s == NOT_FOUND => {
                memory.pending_stop.remove(&machine);
            }
            Ok(s) if s == "RUNNING" || s == "STAGING" || s == "PROVISIONING" => {
                match gce.stop(&machine).await {
                    Ok(()) => {
                        tracing::info!(pool = %pool.name, %machine, "stopped a runner machine that took no work");
                        memory.pending_stop.remove(&machine);
                    }
                    Err(e) => {
                        tracing::warn!(pool = %pool.name, %machine, error = %format!("{e:#}"), "stopping a runner machine failed: trying again");
                    }
                }
            }
            // Stopping, suspending, …: look again next time.
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(pool = %pool.name, %machine, error = %format!("{e:#}"), "looking up a runner machine failed: trying again");
            }
        }
    }
    Ok(())
}

/// The Compute Engine calls a pool needs, authenticated as the machine this server runs on.
struct Gce {
    cfg: GcePoolConfig,
    http: reqwest::Client,
    token: Option<(String, Instant)>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
}

impl Gce {
    fn new(cfg: GcePoolConfig) -> Self {
        Self {
            cfg,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .expect("an HTTP client"),
            token: None,
        }
    }

    /// The service account's access token from the metadata server, kept until shortly before
    /// it expires.
    async fn token(&mut self) -> Result<String> {
        if let Some((t, until)) = &self.token
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        let t: Token = self
            .http
            .get(format!(
                "{}/instance/service-accounts/default/token",
                self.cfg.metadata_url
            ))
            .header("Metadata-Flavor", "Google")
            .send()
            .await
            .context("asking the metadata server for a token")?
            .error_for_status()?
            .json()
            .await?;
        let until = Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(60));
        self.token = Some((t.access_token.clone(), until));
        Ok(t.access_token)
    }

    fn instance_url(&self, name: &str) -> String {
        format!(
            "{}/projects/{}/zones/{}/instances/{name}",
            self.cfg.compute_api, self.cfg.project, self.cfg.zone
        )
    }

    /// `RUNNING`, `TERMINATED` (stopped), `STAGING`, `STOPPING`, …
    async fn status(&mut self, name: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Instance {
            status: String,
        }
        let token = self.token().await?;
        let res = self
            .http
            .get(self.instance_url(name))
            .bearer_auth(token)
            .send()
            .await
            .with_context(|| format!("looking up {name}"))?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(NOT_FOUND.to_owned());
        }
        if !res.status().is_success() {
            bail!("looking up {name}: {}", res.status());
        }
        Ok(res.json::<Instance>().await?.status)
    }

    /// Stops a machine that was started for nothing (its runner took no work).
    async fn stop(&mut self, name: &str) -> Result<()> {
        let token = self.token().await?;
        let res = self
            .http
            .post(format!("{}/stop", self.instance_url(name)))
            .bearer_auth(token)
            // Google refuses a POST with no length (411 Length Required): say it is empty.
            .header(reqwest::header::CONTENT_LENGTH, 0)
            .send()
            .await
            .with_context(|| format!("stopping {name}"))?;
        if !res.status().is_success() {
            bail!("stopping {name}: {}", res.status());
        }
        Ok(())
    }

    /// Sets (`Some`) or removes (`None`) metadata keys on a machine, keeping every other key (its
    /// startup script among them). Compute Engine takes the whole set with the fingerprint it
    /// was read at, so a concurrent change fails rather than being lost.
    async fn set_metadata(&mut self, name: &str, changes: &[(&str, Option<String>)]) -> Result<()> {
        #[derive(Deserialize, Serialize, Clone)]
        struct Item {
            key: String,
            value: String,
        }
        #[derive(Deserialize)]
        struct Metadata {
            fingerprint: String,
            #[serde(default)]
            items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Instance {
            metadata: Metadata,
        }
        let token = self.token().await?;
        let res = self
            .http
            .get(self.instance_url(name))
            .bearer_auth(&token)
            .send()
            .await
            .with_context(|| format!("reading {name}'s metadata"))?;
        if !res.status().is_success() {
            bail!("reading {name}'s metadata: {}", res.status());
        }
        let meta = res.json::<Instance>().await?.metadata;
        let mut items: Vec<Item> = meta
            .items
            .into_iter()
            .filter(|i| !changes.iter().any(|(k, _)| *k == i.key))
            .collect();
        for (key, value) in changes {
            if let Some(value) = value {
                items.push(Item {
                    key: (*key).to_owned(),
                    value: value.clone(),
                });
            }
        }
        let res = self
            .http
            .post(format!("{}/setMetadata", self.instance_url(name)))
            .bearer_auth(token)
            .json(&serde_json::json!({ "fingerprint": meta.fingerprint, "items": items }))
            .send()
            .await
            .with_context(|| format!("setting {name}'s metadata"))?;
        if !res.status().is_success() {
            bail!("setting {name}'s metadata: {}", res.status());
        }
        Ok(())
    }

    async fn start(&mut self, name: &str) -> Result<()> {
        let token = self.token().await?;
        let res = self
            .http
            .post(format!("{}/start", self.instance_url(name)))
            .bearer_auth(token)
            // Google refuses a POST with no length (411 Length Required): say it is empty.
            .header(reqwest::header::CONTENT_LENGTH, 0)
            .send()
            .await
            .with_context(|| format!("starting {name}"))?;
        if !res.status().is_success() {
            bail!("starting {name}: {}", res.status());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_reused_only_while_a_boot_started_now_could_still_redeem_it() {
        let now = Utc::now();
        let boot = chrono::Duration::minutes(10);
        let mut memory = Memory::default();
        // Never given one.
        assert!(!memory.holds_token("m", boot, now));
        // Given one just now (a start that then failed): boot with that one.
        memory.seeded.insert("m".into(), now);
        assert!(memory.holds_token("m", boot, now));
        // 49 minutes ago: a 10-minute boot still ends inside the hour it is good for.
        memory
            .seeded
            .insert("m".into(), now - chrono::Duration::minutes(49));
        assert!(memory.holds_token("m", boot, now));
        // 50 minutes ago: it could expire before the boot redeems it, so a new one.
        memory
            .seeded
            .insert("m".into(), now - chrono::Duration::minutes(50));
        assert!(!memory.holds_token("m", boot, now));
        // Another machine's token is not this one's.
        assert!(!memory.holds_token("n", boot, now));
    }
}
