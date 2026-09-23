use std::{sync::Arc, time::Instant};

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
}

impl AppState {
    pub fn new(config: Config, store: Store, data: DataDir, mailer: Arc<dyn Mailer>) -> Self {
        Self {
            config: Arc::new(config),
            store,
            data,
            mailer,
            started: Instant::now(),
        }
    }
}
