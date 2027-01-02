use std::{sync::Arc, time::Instant};

use crate::auth::ratelimit::RateLimiter;

use lorx_db::Store;

use crate::{config::Config, data::DataDir, mail::Mailer};

/// Shared by every handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub store: Store,
    pub data: DataDir,
    pub mailer: Arc<dyn Mailer>,
    pub started: Instant,
    pub limits: Arc<RateLimiter>,
    /// For outgoing calls (mail provider, breached-password check).
    pub http: reqwest::Client,
    /// Signs device cookies. From `secret_key` or `<data_dir>/secret.key`.
    pub secret: Arc<[u8]>,
    /// How many git requests run at once, overall and per client.
    pub git_slots: Arc<crate::git_http::GitSlots>,
    /// Pushes in progress, and the socket their receive hooks call back on.
    pub hooks: Arc<crate::hooks::Hooks>,
    /// Delivers events from the outbox to whatever acts on them.
    pub events: Arc<dyn crate::events::EventBus>,
    /// Cancelled when the server stops serving: background work (the hook socket, sweeps)
    /// ends with it.
    pub shutdown: tokio_util::sync::CancellationToken,
    /// Cancelled as soon as a graceful stop begins, before in-flight requests finish: what
    /// never finishes on its own (a live event stream) ends here, so the stop can complete.
    pub draining: tokio_util::sync::CancellationToken,
    /// New events fanned out to live streams (`GET /events`).
    pub live: Arc<crate::live::Fanout>,
    /// Where git over SSH is listening, once it is (unset when SSH is off).
    pub ssh_addr: Arc<std::sync::OnceLock<std::net::SocketAddr>>,
    /// Runners removed or drained on this server, by id: a lease waiting for one of them ends
    /// now rather than at its next look (HAL-2179).
    pub runner_changes: tokio::sync::broadcast::Sender<String>,
    /// How many times `POST /runner/lease` has asked the database for a job, since start.
    pub lease_queries: Arc<std::sync::atomic::AtomicU64>,
    /// How many times the reaper has swept for expired leases, since start (HAL-2180).
    pub reaper_sweeps: Arc<std::sync::atomic::AtomicU64>,
    /// Jobs whose log just grew or which just finished, by id: what wakes the log streams open
    /// on this server (HAL-2182). Not durable; a stream also looks again every few seconds.
    pub log_signals: tokio::sync::broadcast::Sender<String>,
    /// The keys secrets are sealed with (HAL-2342); `None` when none is configured.
    pub secret_keys: Option<Arc<crate::secrets::KeyRing>>,
    /// GitHub App credentials for the CI bridge; `None` when none is configured.
    pub github_app: Option<Arc<crate::github_app::GithubApp>>,
    /// Serializes visibility copies for one repository.
    visibility_locks:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Serializes GitHub Check Run updates for one Lorx run.
    check_locks:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Serializes the one GitHub pull request comment for one pull request.
    pr_comment_locks:
        Arc<tokio::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Repositories whose visibility could not be written private, and the copy generation
    /// used to ignore a failure that a newer confirmation has already replaced.
    visibility_hold: Arc<std::sync::Mutex<VisibilityHold>>,
    /// Test hook: the next private visibility write fails after the repository is held.
    fail_visibility_write: Arc<std::sync::atomic::AtomicBool>,
    /// What running jobs' log lines are masked with (HAL-2343).
    pub job_masks: Arc<crate::secrets::JobMasks>,
}

#[derive(Default)]
struct VisibilityHold {
    unconfirmed: std::collections::HashSet<String>,
    epoch: std::collections::HashMap<String, u64>,
}

impl AppState {
    pub async fn visibility_lock(&self, repo_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.visibility_locks.lock().await;
        locks
            .entry(repo_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub async fn check_lock(&self, run_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.check_locks.lock().await;
        locks
            .entry(run_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub async fn pr_comment_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.pr_comment_locks.lock().await;
        locks
            .entry(key.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    /// Readers treat this repository as private until a visibility write succeeds.
    pub fn hold_visibility_unconfirmed(&self, repo_id: &str) {
        self.visibility_hold
            .lock()
            .expect("visibility hold")
            .unconfirmed
            .insert(repo_id.to_owned());
    }

    pub fn clear_visibility_unconfirmed(&self, repo_id: &str) {
        self.visibility_hold
            .lock()
            .expect("visibility hold")
            .unconfirmed
            .remove(repo_id);
    }

    pub fn visibility_unconfirmed(&self, repo_id: &str) -> bool {
        self.visibility_hold
            .lock()
            .expect("visibility hold")
            .unconfirmed
            .contains(repo_id)
    }

    pub fn visibility_epoch(&self, repo_id: &str) -> u64 {
        self.visibility_hold
            .lock()
            .expect("visibility hold")
            .epoch
            .get(repo_id)
            .copied()
            .unwrap_or(0)
    }

    pub fn bump_visibility_epoch(&self, repo_id: &str) {
        let mut hold = self.visibility_hold.lock().expect("visibility hold");
        *hold.epoch.entry(repo_id.to_owned()).or_insert(0) += 1;
    }

    /// A repository whose private write failed stays hidden from readers.
    pub fn conceal_unconfirmed(&self, repo: &mut lorx_core::Repo) {
        if self.visibility_unconfirmed(&repo.id) {
            repo.visibility = lorx_core::Visibility::Private;
        }
    }

    /// Makes the next private visibility write fail, for the fail-closed reader test.
    pub fn fail_next_visibility_write(&self) {
        self.fail_visibility_write
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn take_visibility_write_failure(&self) -> bool {
        self.fail_visibility_write
            .swap(false, std::sync::atomic::Ordering::SeqCst)
    }

    pub fn new(
        config: Config,
        store: Store,
        data: DataDir,
        mailer: Arc<dyn Mailer>,
        http: reqwest::Client,
        secret: Vec<u8>,
    ) -> Self {
        Self {
            git_slots: Arc::new(crate::git_http::GitSlots::new(config.git.max_concurrent)),
            hooks: Arc::new(crate::hooks::Hooks::new(data.root())),
            events: Arc::new(crate::events::DbEventBus::new(store.clone())),
            shutdown: tokio_util::sync::CancellationToken::new(),
            draining: tokio_util::sync::CancellationToken::new(),
            ssh_addr: Arc::new(std::sync::OnceLock::new()),
            runner_changes: tokio::sync::broadcast::channel(256).0,
            lease_queries: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            reaper_sweeps: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            log_signals: tokio::sync::broadcast::channel(4096).0,
            secret_keys: None,
            github_app: None,
            visibility_locks: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            check_locks: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            pr_comment_locks: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            visibility_hold: Arc::new(std::sync::Mutex::new(VisibilityHold::default())),
            fail_visibility_write: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            job_masks: Default::default(),
            live: Arc::new(crate::live::Fanout::new(&config.live)),
            config: Arc::new(config),
            store,
            data,
            mailer,
            started: Instant::now(),
            limits: Arc::new(RateLimiter::default()),
            http,
            secret: secret.into(),
        }
    }
}
