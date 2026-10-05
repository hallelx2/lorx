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
        /// Labels it offers, comma-separated (its os and arch are always added).
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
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
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Register {
            host,
            token,
            name,
            labels,
        } => lorx_runner::register(&host, &token, name, labels),
        Cmd::Run {
            once,
            idle_exit,
            capacity,
        } => lorx_runner::run(capacity.options(once, idle_exit)),
        Cmd::Status => lorx_runner::status(),
    }
}
