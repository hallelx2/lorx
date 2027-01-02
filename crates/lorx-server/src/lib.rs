//! lorx-server: the Lorx API, git hosting (Step 2) and the event bus that feeds the actions
//! and review engines. `lorx serve` runs all of it in one process.

pub mod actions;
pub mod api;
pub mod audit;
pub mod auth;
pub mod authz;
pub mod auto_merge;
pub mod change_requests;
pub mod code;
pub mod code_review;
pub mod community;
pub mod config;
pub mod contributions;
pub mod data;
pub mod error;
pub mod events;
pub mod git;
pub mod git_http;
pub mod github_app;
pub mod github_external;
pub mod github_pr_comment;
pub mod hook_client;
pub mod hooks;
pub mod live;
pub mod mail;
pub mod mcp;
pub mod merge_gate;
pub mod middleware;
pub mod openapi;
pub mod reaper;
pub mod repos;
pub mod runner_pools;
pub mod secrets;
pub mod signatures;
pub mod ssh;
pub mod ssh_keys;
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
    let http = reqwest::Client::builder()
        .user_agent(concat!("lorx/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let mailer: Arc<dyn Mailer> = match opts.mailer {
        Some(m) => m,
        None => match config.mail.provider {
            config::MailProvider::Log => Arc::new(mail::LogMailer),
            config::MailProvider::Resend => {
                let key = config.mail.resend_api_key.clone().ok_or_else(|| {
                    anyhow::anyhow!("mail.provider is resend but mail.resend_api_key is not set")
                })?;
                Arc::new(mail::ResendMailer::new(
                    http.clone(),
                    key,
                    config.mail.from.clone(),
                ))
            }
            config::MailProvider::Smtp => {
                let smtp = config.mail.smtp.as_ref().ok_or_else(|| {
                    anyhow::anyhow!("mail.provider is smtp but [mail.smtp] is not set")
                })?;
                let mailer = mail::SmtpMailer::new(smtp, &config.mail.from)?;
                // Say at once whether the settings work, without holding up the start: a
                // mail server that is briefly unreachable should not stop git hosting.
                match tokio::time::timeout(std::time::Duration::from_secs(20), mailer.check()).await
                {
                    Ok(Ok(())) => tracing::info!(host = %smtp.host, "SMTP sign-in works"),
                    Ok(Err(e)) => {
                        tracing::error!(host = %smtp.host, error = %e, "SMTP sign-in failed: mail will not be sent")
                    }
                    Err(_) => {
                        tracing::error!(host = %smtp.host, "SMTP server did not answer within 20 s")
                    }
                }
                Arc::new(mailer)
            }
        },
    };
    let secret = match &config.secret_key {
        Some(hex_key) => {
            let key = hex::decode(hex_key.trim())
                .map_err(|e| anyhow::anyhow!("secret_key is not hex: {e}"))?;
            anyhow::ensure!(
                key.len() >= 32,
                "secret_key must be at least 32 bytes (64 hex characters)"
            );
            key
        }
        None => data.secret_key().await?,
    };
    let hook_program = match &config.git.hook_program {
        Some(p) => p.clone(),
        None => std::env::current_exe()?,
    };
    // Secrets' key-encryption key (HAL-2342): a configured key that cannot be read stops the
    // server, rather than leaving every secret unreadable; none configured, secrets are off.
    let secret_keys = secrets::KeyRing::load(&config.secrets)?;
    match &secret_keys {
        Some(k) => tracing::info!(kek = k.current_id(), "secrets are on"),
        None => tracing::info!("secrets are off: no secrets.master_key_file"),
    }
    let mut state = AppState::new(config, store, data, mailer, http, secret);
    state.secret_keys = secret_keys.map(std::sync::Arc::new);
    // GitHub App CI bridge: a configured App whose key cannot be read stops the server;
    // none configured, the feature is off and existing deployments are unchanged.
    match &state.config.github_app {
        Some(cfg) => {
            let app = github_app::app_from_config(cfg)?;
            tracing::info!(app_id = %cfg.app_id, "GitHub App CI is on");
            state.github_app = Some(app);
        }
        None => tracing::info!("GitHub App CI is off: no [github_app]"),
    }
    // Pushes are checked and recorded through git's receive hooks (HAL-1491). A server whose
    // hooks git would not run does not start: its pushes would go unchecked.
    state.hooks.install(&hook_program).await?;
    state.hooks.self_test(&state.data.tmp()).await?;
    state.hooks.listen(state.clone()).await?;
    // Copy GitHub visibility before SSH or HTTP can read a repository. A repository that
    // became private while Lorx was down must not be served from the old public row.
    github_app::spawn(state.clone()).await?;
    // git over SSH, when configured (HAL-1432).
    ssh::start(state.clone()).await?;
    // Settles updates no hook reported, once they are older than any push can run: at start
    // (a previous run stopped mid-push) and every few minutes.
    hooks::spawn_reconciler(state.clone());
    audit::spawn_retention(state.clone());
    // Change requests follow pushes to their branches (HAL-1435).
    change_requests::spawn(state.clone());
    contributions::spawn(state.clone());
    actions::spawn(state.clone());
    // Cloud runner machines started when jobs wait (HAL-1707).
    runner_pools::spawn(state.clone());
    // Armed change requests whose moment came while the server was down (HAL-1499).
    auto_merge::resume(&state);
    // New events, fanned out to live streams (HAL-1495).
    live::spawn_tail(state.clone());
    // git left running by a server that died, this one's predecessor included (HAL-1536).
    reaper::spawn(state.clone());
    let router = api::router(state.clone(), opts.extra_api_routes, opts.extra_routes);
    Ok(App { state, router })
}

/// Serves until `shutdown` resolves, then drains in-flight requests.
pub async fn serve(
    listener: TcpListener,
    app: App,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let stop = app.state.shutdown.clone();
    // Live streams never finish on their own: end them the moment the stop begins, so the
    // graceful shutdown below (which waits for every connection) can complete.
    let draining = app.state.draining.clone();
    let shutdown = async move {
        shutdown.await;
        draining.cancel();
    };
    // Connect info gives handlers the peer address (sessions and audit record the client IP).
    let served = axum::serve(
        listener,
        app.router
            .into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await;
    // Background work (the hook socket, sweeps) stops with the server.
    stop.cancel();
    served?;
    Ok(())
}
