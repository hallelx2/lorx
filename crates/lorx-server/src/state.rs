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
}

impl AppState {
    pub fn new(
        config: Config,
        store: Store,
        data: DataDir,
        mailer: Arc<dyn Mailer>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            config: Arc::new(config),
            store,
            data,
            mailer,
            started: Instant::now(),
            limits: Arc::new(RateLimiter::default()),
            http,
        }
    }
}
