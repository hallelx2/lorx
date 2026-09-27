//! `bit setup` (HAL-1682): everything a first run needs, in order, each step showing what is
//! there now before changing anything.
//!
//! 1. git: found, and new enough; if not, how to install it on this system, and stop.
//! 2. Who your commits say they're by: git's `user.name` and `user.email`, kept or changed.
//! 3. Defaults the Lorx flow relies on: `init.defaultBranch` and `push.autoSetupRemote`.
//! 4. Signing in (`bit auth login`), unless this machine already is.
//!
//! Interactive by default; `--yes` accepts what it proposes (for scripts), and `--check` only
//! reports, changes nothing, and exits 1 when something needs doing.

use std::io::{BufRead, IsTerminal, Write};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::{api, auth, hosts};

/// The oldest git bit supports: `init.defaultBranch` arrived in 2.28.
pub const MIN_GIT: (u32, u32) = (2, 28);

pub struct SetupOptions {
    pub host: String,
    pub yes: bool,
    pub check: bool,
    pub name: Option<String>,
    pub email: Option<String>,
    pub default_branch: Option<String>,
    pub no_login: bool,
    pub no_browser: bool,
}

/// The installed git's version, or why there isn't one.
pub enum Git {
    Found {
        version: String,
        major: u32,
        minor: u32,
    },
    Missing,
    Unreadable(String),
}

pub fn find_git() -> Git {
    match Command::new("git").arg("--version").output() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Git::Missing,
        Err(e) => Git::Unreadable(e.to_string()),
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            // "git version 2.47.1", "git version 2.39.3 (Apple Git-146)", "git version 2.45.2.windows.1"
            let version = text
                .strip_prefix("git version ")
                .and_then(|v| v.split_whitespace().next())
                .unwrap_or("")
                .to_owned();
            let mut parts = version.split('.').map(|p| p.parse::<u32>().ok());
            match (parts.next().flatten(), parts.next().flatten()) {
                (Some(major), Some(minor)) => Git::Found {
                    version,
                    major,
                    minor,
                },
                _ => Git::Unreadable(format!("`git --version` said {text:?}")),
            }
        }
    }
}

/// How to install git here, as one command to paste.
pub fn install_hint() -> String {
    if cfg!(target_os = "macos") {
        return "xcode-select --install   (or: brew install git)".into();
    }
    if cfg!(target_os = "windows") {
        return "winget install --id Git.Git -e".into();
    }
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |k: &str| {
        release
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|v| v.trim_matches('"').to_lowercase())
            .unwrap_or_default()
    };
    let family = format!("{} {}", field("ID"), field("ID_LIKE"));
    let has = |w: &str| family.split_whitespace().any(|x| x == w);
    if has("alpine") {
        "sudo apk add git".into()
    } else if has("arch") {
        "sudo pacman -S git".into()
    } else if has("fedora") || has("rhel") || has("centos") {
        "sudo dnf install git".into()
    } else if has("opensuse") || has("suse") {
        "sudo zypper install git".into()
    } else if has("debian") || has("ubuntu") {
        "sudo apt install git".into()
    } else {
        "install git with your system's package manager (https://git-scm.com/downloads)".into()
    }
}

/// git, to run. The first call in a process checks that it is installed and stops, in words
/// rather than an OS error, when it isn't; commands that never run git never ask.
pub fn git() -> Result<Command> {
    static CHECKED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    CHECKED
        .get_or_init(|| require_git().map_err(|e| e.to_string()))
        .clone()
        .map_err(anyhow::Error::msg)?;
    Ok(Command::new("git"))
}

/// Stops a command that needs git when there is none, in words rather than an OS error.
pub fn require_git() -> Result<()> {
    match find_git() {
        Git::Found { .. } => Ok(()),
        Git::Missing => bail!(
            "git isn't installed, and bit runs on top of it.\n  Install it: {}\n  Then run: bit setup",
            install_hint()
        ),
        Git::Unreadable(why) => bail!("git is on your PATH but couldn't be run: {why}"),
    }
}

fn global(key: &str) -> Option<String> {
    let out = Command::new("git")
        .args(["config", "--global", "--get", key])
        .output()
        .ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !v.is_empty()).then_some(v)
}

fn set_global(key: &str, value: &str) -> Result<()> {
    let out = Command::new("git")
        .args(["config", "--global", key, value])
        .output()
        .context("running git config")?;
    if !out.status.success() {
        bail!(
            "git config --global {key} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// Asks on the terminal; answers `default` with `--yes`, and refuses to guess without a terminal.
struct Prompt {
    yes: bool,
}

impl Prompt {
    fn line(&self, question: &str, default: Option<&str>) -> Result<String> {
        if self.yes {
            return Ok(default.unwrap_or_default().to_owned());
        }
        if !std::io::stdin().is_terminal() {
            bail!(
                "bit setup asks questions, and there is no terminal to ask on: run it with --yes (and --name/--email as needed)"
            );
        }
        match default {
            Some(d) if !d.is_empty() => print!("{question} [{d}]: "),
            _ => print!("{question}: "),
        }
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        let answer = answer.trim();
        Ok(if answer.is_empty() {
            default.unwrap_or_default().to_owned()
        } else {
            answer.to_owned()
        })
    }

    fn yes_no(&self, question: &str, default: bool) -> Result<bool> {
        let hint = if default { "Y/n" } else { "y/N" };
        let answer = self.line(&format!("{question} ({hint})"), Some(""))?;
        Ok(match answer.to_lowercase().as_str() {
            "" => default,
            "y" | "yes" => true,
            _ => false,
        })
    }
}

/// A plain check that the value looks like an address git can use.
fn plausible_email(e: &str) -> bool {
    let e = e.trim();
    e.len() >= 3
        && e.contains('@')
        && !e.contains(char::is_whitespace)
        && !e.starts_with('@')
        && !e.ends_with('@')
}

pub fn run(opts: SetupOptions) -> Result<bool> {
    let ask = Prompt {
        yes: opts.yes || opts.check,
    };
    let mut needs_doing = false;
    let note = |ok: bool, what: &str| println!("{} {what}", if ok { "ok  " } else { "todo" });

    // 1. git
    match find_git() {
        Git::Found {
            version,
            major,
            minor,
        } => {
            if (major, minor) < MIN_GIT {
                println!(
                    "todo git {version} is older than bit needs ({}.{} or newer).\n     Update it: {}",
                    MIN_GIT.0,
                    MIN_GIT.1,
                    install_hint()
                );
                return Ok(false);
            }
            note(true, &format!("git {version}"));
        }
        Git::Missing => {
            println!(
                "todo git isn't installed, and bit runs on top of it.\n     Install it: {}\n     Then run bit setup again.",
                install_hint()
            );
            return Ok(false);
        }
        Git::Unreadable(why) => bail!("git is on your PATH but couldn't be run: {why}"),
    }

    // Signed in already? Then its verified emails can be offered for commits.
    let sign_in = sign_in_state(&opts.host, opts.check);
    let signed_in = match &sign_in {
        SignIn::In { user, credential } => user.clone().zip(credential.clone()),
        _ => None,
    };
    let lorx_emails = signed_in
        .as_ref()
        .and_then(|(_, c)| api::verified_emails(&opts.host, c.secret()).ok())
        .unwrap_or_default();

    // 2. Who commits say they're by.
    let name_now = global("user.name");
    let email_now = global("user.email");
    let name = match (&opts.name, &name_now) {
        (Some(n), _) => Some(n.trim().to_owned()),
        (None, Some(now)) => {
            if opts.check
                || ask.yes
                || ask.yes_no(&format!("Commits are by {now}. Keep that name?"), true)?
            {
                None
            } else {
                Some(ask.line("Your name, as commits should show it", Some(now))?)
            }
        }
        (None, None) if opts.check => {
            note(
                false,
                "git has no user.name: commits won't say who made them (bit setup --name \"Your Name\")",
            );
            needs_doing = true;
            None
        }
        (None, None) => {
            let default = signed_in.as_ref().map(|(u, _)| u.as_str());
            let n = ask.line("Your name, as commits should show it", default)?;
            if n.trim().is_empty() {
                bail!("git needs a name for your commits: bit setup --name \"Your Name\"");
            }
            Some(n)
        }
    };
    if let Some(n) = name.filter(|n| name_now.as_deref() != Some(n.as_str())) {
        if n.trim().is_empty() {
            bail!("a commit name can't be empty");
        }
        set_global("user.name", n.trim())?;
        note(
            true,
            &format!("commits are by {} (user.name, changed)", n.trim()),
        );
    } else if let Some(now) = &name_now {
        note(true, &format!("commits are by {now} (user.name)"));
    }

    let suggested = lorx_emails.first().map(String::as_str);
    let mut email_reported = false;
    let email = match (&opts.email, &email_now) {
        (Some(e), _) => Some(e.trim().to_owned()),
        (None, Some(now)) => {
            let counts =
                lorx_emails.is_empty() || lorx_emails.iter().any(|e| e.eq_ignore_ascii_case(now));
            if !counts && !opts.check {
                println!(
                    "     {now} isn't a verified email on your Lorx account, so those commits won't count on your profile."
                );
            }
            if opts.check {
                if counts {
                    note(true, &format!("commits use {now} (user.email)"));
                } else {
                    note(
                        false,
                        &format!(
                            "commits use {now}, which won't count on your profile (bit setup --email {})",
                            suggested.unwrap_or("you@example.com")
                        ),
                    );
                    needs_doing = true;
                }
                email_reported = true;
                None
            } else if ask.yes
                || ask.yes_no(&format!("Commits use {now}. Keep that email?"), counts)?
            {
                None
            } else {
                Some(ask.line("The email your commits should use", suggested.or(Some(now)))?)
            }
        }
        (None, None) if opts.check => {
            note(
                false,
                "git has no user.email: git will refuse to commit (bit setup --email you@example.com)",
            );
            needs_doing = true;
            None
        }
        (None, None) => Some(ask.line("The email your commits should use", suggested)?),
    };
    if let Some(e) = email.filter(|e| email_now.as_deref() != Some(e.as_str())) {
        if !plausible_email(&e) {
            bail!("{e:?} isn't an email address git can use");
        }
        set_global("user.email", e.trim())?;
        note(
            true,
            &format!("commits use {} (user.email, changed)", e.trim()),
        );
    } else if let Some(now) = email_now.as_ref().filter(|_| !email_reported) {
        note(true, &format!("commits use {now} (user.email)"));
    }

    // 3. Defaults.
    let branch_now = global("init.defaultBranch");
    let branch_want = opts
        .default_branch
        .clone()
        .or_else(|| branch_now.clone())
        .unwrap_or_else(|| "main".into());
    match &branch_now {
        Some(now) if *now == branch_want => note(
            true,
            &format!("new repositories start on {now} (init.defaultBranch)"),
        ),
        _ if opts.check => {
            note(
                false,
                &format!(
                    "new repositories start on {} (init.defaultBranch is unset; Lorx uses main)",
                    branch_now.as_deref().unwrap_or("git's default")
                ),
            );
            needs_doing = true;
        }
        _ => {
            if ask.yes || ask.yes_no(&format!("Start new repositories on {branch_want}?"), true)? {
                set_global("init.defaultBranch", &branch_want)?;
                note(
                    true,
                    &format!(
                        "new repositories start on {branch_want} (init.defaultBranch, changed)"
                    ),
                );
            }
        }
    }
    match global("push.autoSetupRemote").as_deref() {
        Some("true") => note(
            true,
            "a new branch pushes without --set-upstream (push.autoSetupRemote)",
        ),
        _ if opts.check => {
            note(
                false,
                "pushing a new branch needs --set-upstream (push.autoSetupRemote is off)",
            );
            needs_doing = true;
        }
        _ => {
            if ask.yes || ask.yes_no("Let git push a new branch without --set-upstream?", true)? {
                set_global("push.autoSetupRemote", "true")?;
                note(
                    true,
                    "a new branch pushes without --set-upstream (push.autoSetupRemote, changed)",
                );
            }
        }
    }

    // 4. Signed in.
    match &sign_in {
        SignIn::In {
            user: Some(user), ..
        } => note(true, &format!("signed in to {} as {user}", opts.host)),
        SignIn::In { user: None, .. } => note(
            true,
            &format!(
                "signed in to {} (the sign-in renews the next time it's used)",
                opts.host
            ),
        ),
        // Not knowing is not the same as signed out: signing in again would replace a sign-in
        // that may be fine, and revoke it.
        SignIn::Unknown(why) => {
            note(
                false,
                &format!(
                    "couldn't check the sign-in to {}: {why}. Run bit setup again once it's reachable.",
                    opts.host
                ),
            );
            needs_doing = true;
        }
        SignIn::Out if opts.check || opts.no_login => {
            note(
                false,
                &format!("not signed in to {} (bit auth login)", opts.host),
            );
            needs_doing = true;
        }
        SignIn::Out => {
            println!("Signing in to {}…", opts.host);
            auth::login(auth::LoginOptions {
                host: opts.host.clone(),
                with_token: false,
                no_browser: opts.no_browser,
                signing_key: None,
                no_signing_key: false,
            })?;
            // Now the account's emails are known: say if commits won't count on the profile.
            if let Some(c) = auth::fresh_credential(&opts.host)?
                && let Ok(emails) = api::verified_emails(&opts.host, c.secret())
                && let Some(now) = global("user.email")
                && !emails.is_empty()
                && !emails.iter().any(|e| e.eq_ignore_ascii_case(&now))
            {
                println!(
                    "     Your commits use {now}, which isn't verified on your Lorx account, so they won't count on your profile.\n     To use {}: bit setup --email {}",
                    emails[0], emails[0]
                );
            }
        }
    }

    if opts.check {
        println!(
            "{}",
            if needs_doing {
                "Some things need doing: run bit setup."
            } else {
                "All set."
            }
        );
    } else if needs_doing {
        println!("Almost: the todo lines above still need doing.");
    } else {
        println!("All set. Try: bit repo create, or bit clone owner/name");
    }
    Ok(!needs_doing)
}

enum SignIn {
    /// A saved sign-in that works. `user` is None when checking found one due to renew: renewing
    /// would change it, and --check changes nothing.
    In {
        user: Option<String>,
        credential: Option<crate::secrets::Credential>,
    },
    Out,
    /// The host couldn't be asked (offline, or it failed): neither in nor out.
    Unknown(String),
}

fn sign_in_state(host: &str, check: bool) -> SignIn {
    let stored = if check {
        crate::secrets::get(host)
    } else {
        auth::fresh_credential(host)
    };
    let credential = match stored {
        Ok(Some(c)) => c,
        Ok(None) => return SignIn::Out,
        Err(e) => return SignIn::Unknown(format!("{e:#}")),
    };
    if check
        && let crate::secrets::Credential::Device { expires_at, .. } = &credential
        && *expires_at <= chrono::Utc::now()
    {
        return SignIn::In {
            user: None,
            credential: None,
        };
    }
    match api::whoami(host, credential.secret()) {
        Ok(Some(user)) => SignIn::In {
            user: Some(user),
            credential: Some(credential),
        },
        Ok(None) => SignIn::Out,
        Err(e) => SignIn::Unknown(format!("{e:#}")),
    }
}

/// The host setup signs in to: the one given, else the usual resolution.
pub fn host(given: Option<&str>) -> Result<String> {
    hosts::resolve(given)
}
