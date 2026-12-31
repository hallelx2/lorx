//! `lorx`: the Lorx server binary.

use std::{net::SocketAddr, path::PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};
use lorx_server::{BuildOptions, Config, build, openapi, serve, telemetry};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(
    name = "lorx",
    version,
    about = "The Lorx server: git hosting, the API and background work in one binary"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the server.
    Serve {
        /// A TOML config file. Settings also come from LORX_* variables; flags win.
        #[arg(long, env = "LORX_CONFIG")]
        config: Option<PathBuf>,
        /// Data directory: repositories, the SQLite database and scratch space.
        #[arg(long)]
        data: Option<PathBuf>,
        /// Address to listen on, e.g. 0.0.0.0:4040.
        #[arg(long)]
        listen: Option<SocketAddr>,
        /// sqlite://… or postgres://… (default: SQLite inside the data directory).
        #[arg(long)]
        database_url: Option<String>,
    },
    /// Undo database migrations applied after a named one, so an older server can start on
    /// this database again. Stop the server and take a backup first. What the undone
    /// migrations stored is lost.
    MigrateDown {
        /// The last migration to keep: the newest one the older server knows.
        #[arg(long)]
        keep: String,
        #[arg(long, env = "LORX_CONFIG")]
        config: Option<PathBuf>,
    },
    /// Print the OpenAPI document for the API.
    Openapi,
    /// Run as one of git's receive hooks. The server installs and runs these; not for use by
    /// hand.
    #[command(hide = true)]
    Hook {
        /// `pre-receive` or `post-receive`.
        name: String,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // A hook is short-lived and synchronous: no runtime, no telemetry, just an exit code.
    if let Cmd::Hook { name } = &cli.cmd {
        std::process::exit(lorx_server::hook_client::run(name));
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(cli))
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.cmd {
        Cmd::Hook { .. } => unreachable!("handled before the runtime starts"),
        Cmd::Openapi => {
            print!("{}", openapi::document_json());
            Ok(())
        }
        Cmd::MigrateDown { keep, config } => {
            let cfg = Config::load(config.as_deref()).map_err(|e| anyhow::anyhow!("{e}"))?;
            let store = lorx_db::Store::connect(&cfg.database_url()).await?;
            let undone = store.migrate_down_to(&keep).await?;
            for name in &undone {
                println!("undone {name}");
            }
            println!(
                "{} migrations undone; the newest is now {keep}",
                undone.len()
            );
            Ok(())
        }
        Cmd::Serve {
            config,
            data,
            listen,
            database_url,
        } => {
            let mut cfg = Config::load(config.as_deref()).map_err(|e| anyhow::anyhow!("{e}"))?;
            if let Some(d) = data {
                cfg.data_dir = d;
            }
            if let Some(l) = listen {
                cfg.listen = l;
            }
            if let Some(u) = database_url {
                cfg.database_url = Some(u);
            }
            let _telemetry = telemetry::init(&cfg)?;
            let listen = cfg.listen;
            let app = build(cfg, BuildOptions::default()).await?;
            let listener = TcpListener::bind(listen)
                .await
                .with_context(|| format!("binding {listen}"))?;
            tracing::info!(address = %listener.local_addr()?, "lorx is listening");
            serve(listener, app, shutdown_signal()).await?;
            tracing::info!("stopped");
            Ok(())
        }
    }
}

/// Ctrl-C or SIGTERM: stop accepting, finish in-flight requests, exit.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}
