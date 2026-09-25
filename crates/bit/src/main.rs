use std::process::Command;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use lorx_core::RepoSlug;

mod api;
mod auth;
mod hosts;
mod import;
mod repo;
mod secrets;

/// bit: the Lorx CLI. Plain git underneath, forge features on top.
#[derive(Parser)]
#[command(name = "bit", version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sign in to a Lorx host, see who you are, sign out.
    #[command(subcommand)]
    Auth(AuthCmd),
    /// Clone a Lorx repository (owner/name) with git.
    Clone {
        repo: RepoSlug,
        dir: Option<String>,
        /// The host to clone from (default: LORX_HOST, then the host you signed in to).
        #[arg(long)]
        host: Option<String>,
    },
    /// Bring history from another forge onto Lorx.
    #[command(subcommand)]
    Import(ImportCmd),
    /// Repositories: create one (and push a checkout to it), list them.
    #[command(subcommand)]
    Repo(RepoCmd),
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
enum AuthCmd {
    /// Sign in: approve this device in the browser, or paste an access token.
    Login {
        /// e.g. lorx.dev or http://localhost:4040
        host: Option<String>,
        /// Read a personal access token from stdin instead of signing in with the browser.
        #[arg(long)]
        with_token: bool,
        /// Print the link instead of opening the browser.
        #[arg(long)]
        no_browser: bool,
        /// A public key to add for signing commits (default: ~/.ssh/id_ed25519.pub if present).
        #[arg(long, value_name = "FILE")]
        signing_key: Option<std::path::PathBuf>,
        /// Do not offer an SSH key for signing.
        #[arg(long, conflicts_with = "signing_key")]
        no_signing_key: bool,
    },
    /// Which hosts you are signed in to, and as whom.
    Status,
    /// Sign out of a host and forget its credential.
    Logout { host: Option<String> },
    /// git's credential helper (git runs this; you do not need to).
    #[command(hide = true)]
    GitCredential { operation: String },
}

#[derive(Subcommand)]
enum ImportCmd {
    /// A GitHub repository's pull requests, with their commits and conversations, as change
    /// requests of the same numbers. Reads GitHub with GITHUB_TOKEN or `gh auth token` (never
    /// sent to Lorx). Running it again adds only what is new.
    Github {
        /// On GitHub: owner/name.
        repo: String,
        /// On Lorx: owner/name (default: yours, with the same name).
        #[arg(long = "to")]
        to: Option<String>,
        #[arg(long)]
        host: Option<String>,
    },
}

#[derive(Subcommand)]
enum RepoCmd {
    /// Create a repository under your account. Inside a git checkout (or with --source), the
    /// checkout gets a remote for it, and --push pushes every branch and tag.
    Create {
        /// The new repository's name.
        name: String,
        /// Visible to everyone (the default is private).
        #[arg(long, conflicts_with = "private")]
        public: bool,
        /// Only you (the default).
        #[arg(long)]
        private: bool,
        /// A one-line description.
        #[arg(long, short)]
        description: Option<String>,
        /// The checkout to connect (default: the current directory).
        #[arg(long, default_value = ".")]
        source: std::path::PathBuf,
        /// The name of the remote to add or repoint.
        #[arg(long, default_value = "lorx")]
        remote: String,
        /// Push every branch and tag once created.
        #[arg(long)]
        push: bool,
        /// The host (default: LORX_HOST, then the host you signed in to).
        #[arg(long)]
        host: Option<String>,
    },
    /// List an account's repositories (yours by default).
    List {
        owner: Option<String>,
        #[arg(long)]
        host: Option<String>,
    },
}

#[derive(Subcommand)]
enum CrCmd {
    Create,
    List,
    View { number: u64 },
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
        Cmd::Auth(AuthCmd::Login {
            host,
            with_token,
            no_browser,
            signing_key,
            no_signing_key,
        }) => auth::login(auth::LoginOptions {
            host: hosts::resolve(host.as_deref())?,
            with_token,
            no_browser,
            signing_key,
            no_signing_key,
        }),
        Cmd::Auth(AuthCmd::Status) => {
            if !auth::status()? {
                std::process::exit(1);
            }
            Ok(())
        }
        Cmd::Auth(AuthCmd::Logout { host }) => auth::logout(&hosts::resolve(host.as_deref())?),
        Cmd::Auth(AuthCmd::GitCredential { operation }) => auth::git_credential(&operation),
        Cmd::Clone { repo, dir, host } => {
            let mut args = vec![
                "clone".into(),
                format!(
                    "{}/{}/{}.git",
                    hosts::resolve(host.as_deref())?,
                    repo.owner,
                    repo.name
                ),
            ];
            args.extend(dir);
            git(&args)
        }
        Cmd::Repo(RepoCmd::Create {
            name,
            public,
            private: _,
            description,
            source,
            remote,
            push,
            host,
        }) => repo::create(repo::CreateOptions {
            host: &hosts::resolve(host.as_deref())?,
            name: &name,
            public,
            description: description.as_deref(),
            source: &source,
            remote: &remote,
            push,
        }),
        Cmd::Repo(RepoCmd::List { owner, host }) => {
            repo::list(&hosts::resolve(host.as_deref())?, owner.as_deref())
        }
        Cmd::Import(ImportCmd::Github { repo, to, host }) => import::github(import::Options {
            host: &hosts::resolve(host.as_deref())?,
            github: &repo,
            target: to.as_deref(),
        }),
        Cmd::Git(args) => git(&args),
        Cmd::Cr(_) | Cmd::Run { .. } | Cmd::Review => {
            bail!("not implemented yet: needs lorx-server API (see docs/ARCHITECTURE.md)")
        }
    }
}
