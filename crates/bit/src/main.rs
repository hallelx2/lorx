use anyhow::Result;
use clap::{Parser, Subcommand};
use lorx_core::RepoSlug;

mod api;
mod auth;
mod ci;
mod ci_secrets;
mod cr;
mod hosts;
mod import;
mod repo;
mod review;
mod runs;
mod secrets;
mod setup;
mod target;
mod ui;
mod upgrade;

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
        /// The host to clone from (default: LORX_HOST, then the host you signed in to, then git.lorx.space).
        #[arg(long)]
        host: Option<String>,
    },
    /// Bring history from another forge onto Lorx.
    #[command(subcommand)]
    Import(ImportCmd),
    /// Repositories: create one (and push a checkout to it), list them.
    #[command(subcommand)]
    Repo(RepoCmd),
    /// Change requests (Lorx's pull requests): open, list, view, check out, diff, merge,
    /// close, reopen and revert them.
    Cr(CrArgs),
    /// Run the workflows in .lorx/actions/ here, with the engine the server uses: what a push
    /// from here would run (only jobs whose paths changed), or the jobs named (`job`, or
    /// `workflow:job`) and what they need. Steps whose inputs passed before are skipped, and a
    /// step several jobs share runs once.
    Run {
        /// Jobs to run (with what they need). Default: what a push would run.
        jobs: Vec<String>,
        /// Every push job, whatever changed.
        #[arg(long, conflicts_with = "jobs")]
        all: bool,
        /// Run every step, even ones that passed with the same inputs (still remembered).
        #[arg(long)]
        no_cache: bool,
        /// Show the plan (and what the cache would skip) without running anything.
        #[arg(long)]
        list: bool,
        /// Print the plan and the results as JSON (output still goes to stderr as it runs).
        #[arg(long)]
        json: bool,
        /// One workflow file instead of every one in .lorx/actions/.
        #[arg(long, value_name = "FILE")]
        file: Option<std::path::PathBuf>,
        /// Only this workflow (.lorx/actions/<name>.yml).
        #[arg(long, short = 'w', value_name = "NAME")]
        workflow: Option<String>,
    },
    /// The workflows in .lorx/actions/, without running them.
    #[command(subcommand)]
    Ci(CiCmd),
    /// CI runs on Lorx: list, view, logs, watch, cancel and rerun.
    Runs(runs::RunsArgs),
    /// Review your changes here, before you push: what changed that other code can see (public
    /// API, routes, API fields, tables, migrations), and what the review engine found. The
    /// same engine the server runs; facts are cached, so unchanged files are not read again.
    Review {
        /// Compare against this commit instead of HEAD.
        #[arg(long, value_name = "REV", conflicts_with = "commit")]
        base: Option<String>,
        /// Only the staged changes.
        #[arg(long, conflicts_with = "commit")]
        staged: bool,
        /// A commit against its parent, instead of your changes.
        #[arg(long, value_name = "REV")]
        commit: Option<String>,
        /// Print the review as JSON.
        #[arg(long)]
        json: bool,
        /// Show every fact change, internal ones (signatures, calls, complexity) too.
        #[arg(long)]
        all: bool,
        /// Exit 1 when a finding is at least this severe (info, low, medium, high, critical).
        #[arg(long, value_name = "SEVERITY")]
        fail_on: Option<String>,
        /// Read every file again instead of using cached facts.
        #[arg(long)]
        no_cache: bool,
        /// In a CI job: review the job's commit (LORX_HEAD) against the run's base (LORX_BASE),
        /// both set by the runner. With no base (a run started by hand, a default branch's first
        /// push) it says so and passes.
        #[arg(long, conflicts_with_all = ["base", "staged", "commit"])]
        ci: bool,
    },
    /// Make this machine a runner: it takes CI jobs from your repositories on Lorx and runs
    /// them here, with the same engine as bit run.
    #[command(subcommand)]
    Runner(RunnerCmd),
    /// Upgrade bit to the latest version (or --version), checked against the release's
    /// SHA256SUMS. At most once a day bit also says, after a command, when a newer one is out
    /// (BIT_NO_UPDATE_CHECK=1 turns that off).
    Upgrade {
        /// A version to install instead of the latest (can go back to an older one).
        #[arg(long)]
        version: Option<String>,
        /// Only say whether a newer version is out.
        #[arg(long, conflicts_with = "version")]
        check: bool,
    },
    /// Get this machine ready: find git (and say how to install it), check the name and email
    /// your commits use, set the defaults Lorx relies on, and sign in. Shows what is there now
    /// before changing anything.
    Setup {
        /// The host to sign in to (default: LORX_HOST, then the host you signed in to, then
        /// git.lorx.space).
        host: Option<String>,
        /// Accept every proposal without asking (for scripts).
        #[arg(long, short = 'y')]
        yes: bool,
        /// Only report what's set and what isn't; change nothing. Exits 1 if something needs doing.
        #[arg(long, conflicts_with_all = ["yes", "name", "email", "default_branch"])]
        check: bool,
        /// The name your commits show (git's user.name).
        #[arg(long)]
        name: Option<String>,
        /// The email your commits use (git's user.email).
        #[arg(long)]
        email: Option<String>,
        /// The branch new repositories start on (default: main).
        #[arg(long, value_name = "BRANCH")]
        default_branch: Option<String>,
        /// Don't sign in.
        #[arg(long)]
        no_login: bool,
        /// Print the sign-in link instead of opening the browser.
        #[arg(long)]
        no_browser: bool,
    },
    /// Anything else is passed straight to git.
    #[command(external_subcommand)]
    Git(Vec<String>),
}

#[derive(Subcommand)]
enum CiCmd {
    /// Draw the plan as a graph: jobs as nodes, needs as edges, levels as ranks, and what the
    /// step cache would skip. Paste Mermaid into Markdown (or a mermaid.live page) to see it.
    Graph {
        /// Jobs to draw, with what they need (`job` or `workflow:job`). Default: what a push
        /// from here would run.
        jobs: Vec<String>,
        /// Every push job, whatever changed.
        #[arg(long, conflicts_with = "jobs")]
        all: bool,
        /// mermaid (default), dot or json.
        #[arg(long, default_value = "mermaid", value_parser = ["mermaid", "dot", "json"])]
        format: String,
        /// Only this workflow.
        #[arg(long, short = 'w', value_name = "NAME")]
        workflow: Option<String>,
    },
    /// Check the workflows in .lorx/actions/: their problems with line and column (as compilers
    /// print them), and the plan a push makes. Exits 1 when any has errors.
    Check {
        /// One workflow file instead of every one in .lorx/actions/.
        #[arg(long, value_name = "FILE")]
        file: Option<std::path::PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum AuthCmd {
    /// Sign in: approve this device in the browser, or paste an access token.
    Login {
        /// e.g. git.lorx.space (the default) or http://localhost:4040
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

/// The repository is the one this checkout's remote points at on a Lorx host you are signed in
/// to (or LORX_HOST), unless --repo names another.
#[derive(clap::Args)]
struct CrArgs {
    /// The repository, as owner/name (default: this checkout's Lorx remote).
    #[arg(long, global = true, value_name = "OWNER/NAME")]
    repo: Option<RepoSlug>,
    /// The Lorx host (default: LORX_HOST, else the hosts you signed in to and then git.lorx.space,
    /// matched against this checkout's remotes).
    #[arg(long, global = true)]
    host: Option<String>,
    #[command(subcommand)]
    cmd: CrCmd,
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
        /// The host (default: LORX_HOST, then the host you signed in to, then git.lorx.space).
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
enum RunnerCmd {
    /// Register this machine, with a one-time token from Settings, then Runners (on your
    /// account or on one repository).
    Register {
        /// The host (default: LORX_HOST, then the host you signed in to, then git.lorx.space).
        host: Option<String>,
        /// The `lorx_rr_…` registration token.
        #[arg(long, env = "LORX_RUNNER_TOKEN")]
        token: String,
        /// What to call it (default: this machine's name).
        #[arg(long)]
        name: Option<String>,
        /// Labels it offers, comma-separated (os, arch, cpu, memory and docker are always added).
        /// Jobs that ask for `runner: <label>` go to a runner with that label.
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
    },
    /// Register this machine and, with --service, keep it running in the background.
    Install {
        /// The Lorx host (default: LORX_HOST, then the host you signed in to, then git.lorx.space).
        #[arg(long)]
        server: Option<String>,
        /// The `lorx_rr_…` registration token. Optional when this machine is already registered
        /// and you are only adding `--service`.
        #[arg(long, env = "LORX_RUNNER_TOKEN")]
        token: Option<String>,
        /// What to call it (default: this machine's name).
        #[arg(long)]
        name: Option<String>,
        /// Extra labels, comma-separated (os, arch, cpu, memory and docker are always added).
        /// Jobs that ask for `runner: <label>` go to a runner with that label.
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
        /// Install and start a user-level background service (systemd on Linux, launchd on macOS).
        #[arg(long)]
        service: bool,
    },
    /// Take jobs and run them, until Ctrl-C (once: finish the job in hand; twice: stop now).
    Run {
        /// Run one job, then stop.
        #[arg(long)]
        once: bool,
        /// Stop after this long with no job (90s, 15m, 2h): for a cloud machine that powers off
        /// when idle, so it costs nothing until Lorx starts it again.
        #[arg(long, value_parser = lorx_runner::parse_duration)]
        idle_exit: Option<std::time::Duration>,
        #[command(flatten)]
        capacity: lorx_runner::Capacity,
    },
    /// Show which host this runner is registered with, and its labels.
    Status,
    /// Stop the background service if it is installed, and remove the local registration.
    #[command(visible_alias = "uninstall")]
    Unregister,
}

#[derive(Subcommand)]
enum CrCmd {
    /// Open a change request from the current branch, pushing it first if the remote's copy is
    /// missing or behind (git push -u).
    ///
    /// The title and description default to the branch's commit when it has exactly one; with
    /// several, your editor opens (git's editor: GIT_EDITOR, core.editor, VISUAL or EDITOR).
    Create {
        /// The branch to merge into (default: the repository's default branch).
        #[arg(long)]
        base: Option<String>,
        /// The title (default: the single commit's subject, else asked in the editor).
        #[arg(long, short)]
        title: Option<String>,
        /// The description (default: the single commit's body).
        #[arg(long, short, conflicts_with = "body_file")]
        body: Option<String>,
        /// Read the description from a file, or from stdin with -.
        #[arg(long, short = 'F', value_name = "FILE")]
        body_file: Option<String>,
        /// Open it as a draft, which cannot merge until marked ready.
        #[arg(long, short)]
        draft: bool,
    },
    /// List change requests: number, title, head → base, author, state, last update.
    #[command(visible_alias = "ls")]
    List {
        /// open (drafts included), draft, merged, closed or all.
        #[arg(long, short, default_value = "open", value_parser = ["open", "draft", "merged", "closed", "all"])]
        state: String,
        /// Only those opened by this username.
        #[arg(long, short = 'A')]
        author: Option<String>,
        /// At most this many.
        #[arg(long, short = 'L', default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..=10_000))]
        limit: u64,
        /// Print the API's JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Show a change request: state, author, branches, whether it merges cleanly (and which
    /// files conflict), revisions, recent timeline and description.
    View {
        number: u64,
        /// Print the API's JSON.
        #[arg(long)]
        json: bool,
    },
    /// Fetch a change request's head branch and switch to it locally.
    #[command(visible_alias = "co")]
    Checkout {
        number: u64,
        /// The local branch to use (default: the head branch's name).
        #[arg(long, short)]
        branch: Option<String>,
        /// Reset the local branch to the head even if it has commits the head does not.
        #[arg(long, short)]
        force: bool,
    },
    /// Show a change request's changes as a diff (the head against where it left the base).
    Diff {
        number: u64,
        /// Only the names of the changed files.
        #[arg(long)]
        name_only: bool,
        /// Colour the diff: auto (on a terminal, unless NO_COLOR), always or never.
        #[arg(long, default_value = "auto", value_parser = ["auto", "always", "never"])]
        color: String,
    },
    /// Merge a change request on the server, or arm it to merge itself (--auto).
    Merge {
        number: u64,
        /// A merge commit (the default).
        #[arg(long, group = "method")]
        merge: bool,
        /// One commit with the whole change.
        #[arg(long, group = "method")]
        squash: bool,
        /// Replay each commit onto the base.
        #[arg(long, group = "method")]
        rebase: bool,
        /// Delete the head branch after merging (and your local copy, if it holds nothing more).
        #[arg(long, short)]
        delete_branch: bool,
        /// Merge on the server as soon as it can (open, not a draft, merging cleanly), even with
        /// this machine off. Merges at once if it already can.
        #[arg(long, conflicts_with = "disable_auto")]
        auto: bool,
        /// Disarm auto-merge.
        #[arg(long, conflicts_with_all = ["merge", "squash", "rebase", "delete_branch", "subject", "body"])]
        disable_auto: bool,
        /// The merge or squash commit's title (default: one naming the change request).
        #[arg(long, short)]
        subject: Option<String>,
        /// The merge or squash commit's message body.
        #[arg(long, short)]
        body: Option<String>,
    },
    /// Close a change request without merging it.
    Close {
        number: u64,
        /// Why, shown on its timeline.
        #[arg(long, short)]
        reason: Option<String>,
    },
    /// Reopen a closed change request.
    Reopen { number: u64 },
    /// Mark a draft ready for review (or, with --undo, turn it back into a draft).
    Ready {
        number: u64,
        /// Turn it back into a draft.
        #[arg(long)]
        undo: bool,
    },
    /// Open a change request that takes back a merged one: one commit on a new branch.
    Revert {
        number: u64,
        /// The new request's title (default: Revert "<title>").
        #[arg(long, short)]
        title: Option<String>,
        /// Said after "Reverts #n." in its description.
        #[arg(long, short)]
        body: Option<String>,
        /// Open it as a draft.
        #[arg(long, short)]
        draft: bool,
    },
}

fn run_cr(args: CrArgs) -> Result<()> {
    let ctx = cr::Ctx::new(args.repo.as_ref(), args.host.as_deref())?;
    match args.cmd {
        CrCmd::Create {
            base,
            title,
            body,
            body_file,
            draft,
        } => cr::create(
            &ctx,
            cr::CreateOptions {
                base,
                title,
                body,
                body_file,
                draft,
            },
        ),
        CrCmd::List {
            state,
            author,
            limit,
            json,
        } => cr::list(
            &ctx,
            cr::ListOptions {
                state,
                author,
                limit: limit as usize,
                json,
            },
        ),
        CrCmd::View { number, json } => cr::view(&ctx, number, json),
        CrCmd::Checkout {
            number,
            branch,
            force,
        } => cr::checkout(&ctx, number, branch, force),
        CrCmd::Diff {
            number,
            name_only,
            color,
        } => cr::diff(&ctx, number, name_only, &color),
        CrCmd::Merge {
            number,
            merge: _,
            squash,
            rebase,
            delete_branch,
            auto,
            disable_auto,
            subject,
            body,
        } => cr::merge(
            &ctx,
            number,
            cr::MergeOptions {
                method: if squash {
                    "squash"
                } else if rebase {
                    "rebase"
                } else {
                    "merge"
                },
                delete_branch,
                auto,
                disable_auto,
                subject,
                body,
            },
        ),
        CrCmd::Close { number, reason } => cr::close(&ctx, number, reason),
        CrCmd::Reopen { number } => cr::reopen(&ctx, number),
        CrCmd::Ready { number, undo } => cr::ready(&ctx, number, undo),
        CrCmd::Revert {
            number,
            title,
            body,
            draft,
        } => cr::revert(&ctx, number, title, body, draft),
    }
}

fn git(args: &[String]) -> Result<()> {
    let status = setup::git()?.args(args).status()?;
    if !status.success() {
        return Err(Exit(status.code().unwrap_or(1)).into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let cmd = Cli::parse().cmd;
    // Commands whose output another program reads, and upgrading itself, never get the notice.
    let quiet = matches!(
        cmd,
        Cmd::Upgrade { .. } | Cmd::Auth(AuthCmd::GitCredential { .. })
    );
    let notice = upgrade::Notice::start(upgrade::notice_wanted(quiet));
    let result = run(cmd);
    notice.finish();
    if let Err(e) = &result
        && let Some(Exit(code)) = e.downcast_ref::<Exit>()
    {
        std::process::exit(*code);
    }
    result
}

/// Ends bit with this exit code and no message: whatever went wrong has been said already.
/// main exits with it once the upgrade notice is done.
#[derive(Debug)]
pub(crate) struct Exit(pub(crate) i32);

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "exit {}", self.0)
    }
}

impl std::error::Error for Exit {}

fn run(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Setup {
            host,
            yes,
            check,
            name,
            email,
            default_branch,
            no_login,
            no_browser,
        } => {
            let ok = setup::run(setup::SetupOptions {
                host: setup::host(host.as_deref())?,
                yes,
                check,
                name,
                email,
                default_branch,
                no_login,
                no_browser,
            })?;
            if ok { Ok(()) } else { Err(Exit(1).into()) }
        }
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
            if auth::status()? {
                Ok(())
            } else {
                Err(Exit(1).into())
            }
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
        Cmd::Upgrade { version, check } => upgrade::run(upgrade::UpgradeOptions { version, check }),
        Cmd::Cr(args) => run_cr(args),
        Cmd::Run {
            jobs,
            all,
            no_cache,
            list,
            json,
            file,
            workflow,
        } => ci::run(ci::RunOptions {
            jobs,
            all,
            no_cache,
            list,
            json,
            file,
            workflow,
        }),
        Cmd::Ci(CiCmd::Check { file, json }) => ci::check(ci::CheckOptions { file, json }),
        Cmd::Ci(CiCmd::Graph {
            jobs,
            all,
            format,
            workflow,
        }) => ci::graph(ci::GraphOptions {
            jobs,
            all,
            format,
            workflow,
        }),
        Cmd::Runs(args) => runs::dispatch(args),
        Cmd::Runner(c) => {
            lorx_runner::identify(lorx_runner::Identity {
                command: "bit runner".to_owned(),
                version: format!("bit {}", env!("CARGO_PKG_VERSION")),
            });
            match c {
                RunnerCmd::Register {
                    host,
                    token,
                    name,
                    labels,
                } => lorx_runner::register(&hosts::resolve(host.as_deref())?, &token, name, labels),
                RunnerCmd::Install {
                    server,
                    token,
                    name,
                    labels,
                    service,
                } => lorx_runner::install(lorx_runner::InstallOptions {
                    host: hosts::resolve(server.as_deref())?,
                    token,
                    name,
                    labels,
                    service,
                }),
                RunnerCmd::Run {
                    once,
                    idle_exit,
                    capacity,
                } => lorx_runner::run(capacity.options(once, idle_exit)),
                RunnerCmd::Status => lorx_runner::status(),
                RunnerCmd::Unregister => lorx_runner::unregister(),
            }
        }
        Cmd::Review {
            base,
            staged,
            commit,
            json,
            all,
            fail_on,
            no_cache,
            ci,
        } => review::review(review::ReviewOptions {
            base,
            staged,
            commit,
            json,
            all,
            fail_on,
            no_cache,
            ci,
        }),
    }
}
