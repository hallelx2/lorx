//! Cloud runners that cost only when used (HAL-1707). A pool is a set of stopped cloud machines,
//! each registered as a runner that powers itself off after some idle time
//! (`bit runner run --idle-exit`). Every few seconds this looks for work no runner has taken:
//! a job of the pool's owner that has waited past `start_after_secs` and could run with the
//! pool's labels. For each such job it starts one stopped machine of the pool (a job already
//! queued starts at most one), which boots, runs its runner, and leases it.
//!
//! Only machines that are stopped are started, and never the same one twice within a few
//! minutes (it may still be booting), so a burst of jobs cannot start one machine over and over.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    config::{GcePoolConfig, RunnerPoolConfig},
    state::AppState,
};

/// How often waiting work is looked for.
const EVERY: Duration = Duration::from_secs(5);
/// A machine just started is left alone this long: it is booting.
const RESTART_AFTER: Duration = Duration::from_secs(180);

/// Starts one background task per configured pool.
pub fn spawn(state: AppState) {
    for pool in state.config.runner_pools.clone() {
        let state = state.clone();
        tokio::spawn(async move {
            let mut gce = Gce::new(pool.gce.clone());
            let mut started: HashMap<String, Instant> = HashMap::new();
            tracing::info!(pool = %pool.name, machines = pool.gce.instances.len(), "runner pool watching for waiting jobs");
            loop {
                tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    () = tokio::time::sleep(EVERY) => {}
                }
                if let Err(e) = tick(&state, &pool, &mut gce, &mut started).await {
                    tracing::warn!(pool = %pool.name, error = %format!("{e:#}"), "runner pool check failed");
                }
            }
        });
    }
}

/// One look: how many jobs wait for this pool, and start that many stopped machines.
async fn tick(
    state: &AppState,
    pool: &RunnerPoolConfig,
    gce: &mut Gce,
    started: &mut HashMap<String, Instant>,
) -> Result<()> {
    let Some(owner) = state.store.user_by_username(&pool.owner).await? else {
        bail!("the pool's owner {:?} has no account here", pool.owner);
    };
    let before = chrono::Utc::now() - chrono::Duration::seconds(pool.start_after_secs as i64);
    let waiting = state
        .store
        .waiting_job_labels(&owner.id, before, 200)
        .await?
        .into_iter()
        .filter(|wanted| wanted.iter().all(|l| pool.labels.contains(l)))
        .count();
    if waiting == 0 {
        return Ok(());
    }
    // Machines started a moment ago count as on their way.
    started.retain(|_, at| at.elapsed() < RESTART_AFTER);
    let mut need = waiting.saturating_sub(started.len());
    for name in &pool.gce.instances {
        if need == 0 {
            break;
        }
        if started.contains_key(name) {
            continue;
        }
        let status = gce.status(name).await?;
        if status != "TERMINATED" {
            // Running (busy with other work, or about to take this), or on its way up or down.
            continue;
        }
        gce.start(name).await?;
        tracing::info!(pool = %pool.name, machine = %name, waiting, "started a runner machine for waiting jobs");
        started.insert(name.clone(), Instant::now());
        need -= 1;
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
        if !res.status().is_success() {
            bail!("looking up {name}: {}", res.status());
        }
        Ok(res.json::<Instance>().await?.status)
    }

    async fn start(&mut self, name: &str) -> Result<()> {
        let token = self.token().await?;
        let res = self
            .http
            .post(format!("{}/start", self.instance_url(name)))
            .bearer_auth(token)
            .send()
            .await
            .with_context(|| format!("starting {name}"))?;
        if !res.status().is_success() {
            bail!("starting {name}: {}", res.status());
        }
        Ok(())
    }
}
