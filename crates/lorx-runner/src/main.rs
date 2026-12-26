//! lorx-runner: the runner on its own, for machines without bit. `bit runner` is the same.

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "lorx-runner",
    version,
    about = "Runs Lorx CI jobs on this machine"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Register this machine with a Lorx host, using a one-time registration token (make one in
    /// your settings, or with the API).
    Register {
        /// e.g. https://git.lorx.space
        host: String,
        /// The `lorx_rr_…` registration token.
        #[arg(long, env = "LORX_RUNNER_TOKEN")]
        token: String,
        /// What to call it (default: this machine's name).
        #[arg(long)]
        name: Option<String>,
        /// Labels it offers, comma-separated (os, arch, cpu, memory and docker are always added).
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
    },
    /// Register this machine and, with --service, keep it running in the background.
    Install {
        /// The `lorx_rr_…` registration token. Optional when this machine is already registered
        /// and you are only adding `--service`.
        #[arg(long, env = "LORX_RUNNER_TOKEN")]
        token: Option<String>,
        /// The Lorx host (default: LORX_HOST, then https://git.lorx.space).
        #[arg(long, env = "LORX_HOST")]
        server: Option<String>,
        /// What to call it (default: this machine's name).
        #[arg(long)]
        name: Option<String>,
        /// Extra labels, comma-separated (os, arch, cpu, memory and docker are always added).
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
        /// Install and start a user-level background service (systemd on Linux, launchd on macOS).
        #[arg(long)]
        service: bool,
    },
    /// Take jobs and run them, until Ctrl-C.
    Run {
        /// Run one job, then stop (waits for it).
        #[arg(long)]
        once: bool,
        /// Stop after this long with no job (90s, 15m, 2h): for a cloud machine that powers off
        /// when idle, so it costs nothing until Lorx starts it again.
        #[arg(long, value_parser = lorx_runner::parse_duration)]
        idle_exit: Option<std::time::Duration>,
        #[command(flatten)]
        capacity: lorx_runner::Capacity,
    },
    /// Show which host this runner is registered with.
    Status,
    /// Stop the background service if it is installed, and remove the local registration.
    #[command(visible_alias = "uninstall")]
    Unregister,
}

fn host(server: Option<String>) -> Result<String> {
    let raw = server
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LORX_HOST").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "https://git.lorx.space".to_owned());
    lorx_runner::check_host(&raw)
}

fn main() -> Result<()> {
    lorx_runner::identify(lorx_runner::Identity {
        command: "lorx-runner".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    });
    match Cli::parse().cmd {
        Cmd::Register {
            host,
            token,
            name,
            labels,
        } => lorx_runner::register(&host, &token, name, labels),
        Cmd::Install {
            token,
            server,
            name,
            labels,
            service,
        } => lorx_runner::install(lorx_runner::InstallOptions {
            host: host(server)?,
            token,
            name,
            labels,
            service,
        }),
        Cmd::Run {
            once,
            idle_exit,
            capacity,
        } => lorx_runner::run(capacity.options(once, idle_exit)),
        Cmd::Status => lorx_runner::status(),
        Cmd::Unregister => lorx_runner::unregister(),
    }
}
