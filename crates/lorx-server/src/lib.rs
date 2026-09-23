//! lorx-server: the Lorx API, git hosting (Step 2) and the event bus that feeds the actions
//! and review engines. `lorx serve` runs all of it in one process.

pub mod api;
pub mod config;
pub mod data;
pub mod error;
pub mod mail;
pub mod middleware;
pub mod openapi;
pub mod state;
pub mod telemetry;

use std::{future::Future, sync::Arc};

use axum::Router;
use tokio::net::TcpListener;

pub use config::Config;
pub use state::AppState;

use crate::{data::DataDir, mail::Mailer};

/// Things a caller can swap in when building the server (tests use all of them).
#[derive(Default)]
pub struct BuildOptions {
    /// Where outgoing mail goes. Defaults to logging it.
    pub mailer: Option<Arc<dyn Mailer>>,
    /// Extra JSON routes mounted under `/api/v1`, with everything the API routes get: request
    /// id, tracing, panic handling and the request timeout.
    pub extra_api_routes: Option<Router<AppState>>,
    /// Extra routes mounted at the root, outside `/api/v1`: request id, tracing and panic
    /// handling, but no request timeout (git transfers and streams are long by nature).
    pub extra_routes: Option<Router<AppState>>,
}

/// A built server: state plus the router, ready to serve.
pub struct App {
    pub state: AppState,
    pub router: Router,
}

/// Prepares storage, connects to the database, runs migrations and builds the router.
pub async fn build(config: Config, opts: BuildOptions) -> anyhow::Result<App> {
    let data = DataDir::prepare(&config.data_dir).await?;
    let database_url = config.database_url();
    let store = lorx_db::Store::connect(&database_url).await?;
    store.migrate().await?;
    let instance = store.instance().await?;
    tracing::info!(instance = %instance.id, backend = store.backend().as_str(), data = %data.root().display(), "storage ready");
    let mailer = opts.mailer.unwrap_or_else(|| Arc::new(mail::LogMailer));
    let state = AppState::new(config, store, data, mailer);
    let router = api::router(state.clone(), opts.extra_api_routes, opts.extra_routes);
    Ok(App { state, router })
}

/// Serves until `shutdown` resolves, then drains in-flight requests.
pub async fn serve(
    listener: TcpListener,
    app: App,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    axum::serve(listener, app.router)
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}
