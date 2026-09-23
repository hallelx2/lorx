use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use lorx_core::RepoSlug;
use std::process::Command;

/// bit: the Lorx CLI. Plain git underneath, forge features on top.
#[derive(Parser)]
#[command(name = "bit", version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Clone a Lorx repository (owner/name) with git.
    Clone { repo: RepoSlug, dir: Option<String> },
    /// Change requests (Lorx's pull requests).
    #[command(subcommand)]
    Cr(CrCmd),
    /// Run a workflow from .lorx/workflows locally, same engine as the server.
    Run { workflow: String },
    /// Ask the review engine to review the working diff before you push.
    Review,
    /// Anything else is passed straight to git.
    #[command(external_subcommand)]
    Git(Vec<String>),
}

#[derive(Subcommand)]
enum CrCmd {
    Create,
    List,
    View { number: u64 },
}

fn host() -> String {
    std::env::var("LORX_HOST").unwrap_or_else(|_| "http://localhost:4040".into())
}

fn git(args: &[String]) -> Result<()> {
    let status = Command::new("git").args(args).status()?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Clone { repo, dir } => {
            let mut args = vec![
                "clone".into(),
                format!("{}/{}/{}.git", host(), repo.owner, repo.name),
            ];
            args.extend(dir);
            git(&args)
        }
        Cmd::Git(args) => git(&args),
        Cmd::Cr(_) | Cmd::Run { .. } | Cmd::Review => {
            bail!("not implemented yet: needs lorx-server API (see docs/ARCHITECTURE.md)")
        }
    }
}
