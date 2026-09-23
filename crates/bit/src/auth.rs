//! `bit auth login | status | logout`, and bit as git's credential helper.
//!
//! **Login** runs the device flow: bit shows a code, opens the browser at the host's `/device`
//! page, and polls until the person approves. `--with-token` takes a personal access token on
//! stdin instead. Either way the secret goes to the OS keychain and bit registers itself as
//! git's credential helper for that host only, so a plain `git push` there needs no prompt.
//!
//! **The credential helper** hands git the access token, refreshing it first when it is about to
//! expire. Refreshing happens under a lock file: two git processes refreshing at once would
//! present the same refresh token twice, which the server treats as theft and answers by
//! signing the device out.
//!
//! Tokens are never printed and never written to a file.

use std::{
    io::{BufRead, Write},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use chrono::Utc;

use crate::{
    api::{self, TokenAnswer},
    hosts::{self, HostEntry, Hosts},
    secrets::{self, Credential},
};

/// Refresh when an access token has less than this left.
const REFRESH_MARGIN: chrono::Duration = chrono::Duration::seconds(60);

pub struct LoginOptions {
    pub host: String,
    pub with_token: bool,
    pub no_browser: bool,
    /// A public key file to add for signing, or `None` to look for the usual one.
    pub signing_key: Option<std::path::PathBuf>,
    pub no_signing_key: bool,
}

fn signing_key(opts: &LoginOptions) -> Result<Option<String>> {
    if opts.no_signing_key {
        return Ok(None);
    }
    let path = match &opts.signing_key {
        Some(p) => p.clone(),
        None => match dirs::home_dir() {
            Some(home) => home.join(".ssh/id_ed25519.pub"),
            None => return Ok(None),
        },
    };
    match std::fs::read_to_string(&path) {
        Ok(key) => {
            if key.contains("PRIVATE KEY") {
                bail!("{} is a private key: give the .pub file", path.display());
            }
            Ok(Some(key.trim().to_owned()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && opts.signing_key.is_none() => {
            Ok(None)
        }
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn open_browser(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

pub fn login(opts: LoginOptions) -> Result<()> {
    let host = &opts.host;
    let credential = if opts.with_token {
        let mut token = String::new();
        std::io::stdin().read_line(&mut token)?;
        let token = token.trim().to_owned();
        if token.is_empty() {
            bail!(
                "no token on stdin: pipe one in, e.g. `bit auth login {host} --with-token < token.txt`"
            );
        }
        Credential::Token { token }
    } else {
        device_login(&opts)?
    };
    let username = api::whoami(host, credential.secret())?
        .context("the host did not accept the new credential")?;
    secrets::set(host, &credential)?;
    let mut all = Hosts::load()?;
    all.hosts.insert(
        host.clone(),
        HostEntry {
            username: username.clone(),
        },
    );
    if all.default.is_none() {
        all.default = Some(host.clone());
    }
    all.save()?;
    configure_git(host)?;
    println!("Signed in as {username} on {host}");
    Ok(())
}

fn device_login(opts: &LoginOptions) -> Result<Credential> {
    let host = &opts.host;
    let key = signing_key(opts)?;
    let code = api::device_code(host, key.as_deref())?;
    println!("! First copy your one-time code: {}", code.user_code);
    println!("  Open {} and enter it.", code.verification_uri);
    let browser = !opts.no_browser && std::env::var_os("LORX_NO_BROWSER").is_none();
    if browser {
        open_browser(&code.verification_uri_complete);
    }
    println!("  Waiting for you to approve…");
    let _ = std::io::stdout().flush();
    let deadline = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = Duration::from_secs(code.interval.max(1));
    loop {
        if Instant::now() >= deadline {
            bail!("the code expired before it was approved; run bit auth login again");
        }
        std::thread::sleep(interval);
        match api::poll(host, &code.device_code)? {
            TokenAnswer::Tokens(t) => {
                if t.ssh_key_added {
                    println!("Added {}'s key for signing", api::machine_name());
                }
                return Ok(Credential::Device {
                    expires_at: Utc::now() + chrono::Duration::seconds(t.expires_in),
                    access_token: t.access_token,
                    refresh_token: t.refresh_token,
                });
            }
            TokenAnswer::Error(e) => match e.as_str() {
                "authorization_pending" => {}
                "slow_down" => interval += Duration::from_secs(5),
                "access_denied" => bail!("the sign-in was denied"),
                "expired_token" => {
                    bail!("the code expired before it was approved; run bit auth login again")
                }
                other => bail!("sign-in failed: {other}"),
            },
        }
    }
}

/// The git config key that scopes a credential helper to one host.
fn helper_key(host: &str) -> String {
    format!("credential.{host}.helper")
}

fn git_config(args: &[&str]) -> Result<std::process::Output> {
    std::process::Command::new("git")
        .args(["config", "--global"])
        .args(args)
        .output()
        .context("running git config")
}

/// Registers bit as git's credential helper for `host` only: an empty value first clears any
/// helpers inherited for that URL, then bit.
fn configure_git(host: &str) -> Result<()> {
    let exe = std::env::current_exe().context("finding the bit executable")?;
    let helper = format!("!'{}' auth git-credential", exe.display());
    let key = helper_key(host);
    let _ = git_config(&["--unset-all", &key]);
    for value in ["", helper.as_str()] {
        let out = git_config(&["--add", &key, value])?;
        if !out.status.success() {
            bail!(
                "git config failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }
    Ok(())
}

/// A credential that is good to use now: refreshes a device token about to expire, under a lock
/// so concurrent callers refresh once.
pub fn fresh_credential(host: &str) -> Result<Option<Credential>> {
    let Some(c) = secrets::get(host)? else {
        return Ok(None);
    };
    let Credential::Device { expires_at, .. } = &c else {
        return Ok(Some(c));
    };
    if *expires_at - Utc::now() > REFRESH_MARGIN {
        return Ok(Some(c));
    }
    let dir = hosts::config_dir()?;
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::create(dir.join("refresh.lock"))?;
    lock.lock()
        .context("waiting for another bit to finish refreshing")?;
    // Another process may have refreshed while this one waited.
    let Some(c) = secrets::get(host)? else {
        return Ok(None);
    };
    let Credential::Device {
        expires_at,
        refresh_token,
        ..
    } = &c
    else {
        return Ok(Some(c));
    };
    if *expires_at - Utc::now() > REFRESH_MARGIN {
        return Ok(Some(c));
    }
    match api::refresh(host, refresh_token)? {
        TokenAnswer::Tokens(t) => {
            let fresh = Credential::Device {
                expires_at: Utc::now() + chrono::Duration::seconds(t.expires_in),
                access_token: t.access_token,
                refresh_token: t.refresh_token,
            };
            secrets::set(host, &fresh)?;
            Ok(Some(fresh))
        }
        TokenAnswer::Error(e) if e == "invalid_grant" => {
            // Signed out elsewhere (or the token was stolen and used): forget it.
            secrets::delete(host)?;
            Ok(None)
        }
        TokenAnswer::Error(e) => bail!("refreshing the sign-in failed: {e}"),
    }
}

pub fn status() -> Result<bool> {
    let all = Hosts::load()?;
    if all.hosts.is_empty() {
        println!("Not signed in to any Lorx host. Run bit auth login <host>.");
        return Ok(false);
    }
    let mut ok = true;
    for (host, entry) in &all.hosts {
        let default = if all.default.as_deref() == Some(host.as_str()) {
            " (default)"
        } else {
            ""
        };
        match fresh_credential(host)? {
            None => {
                ok = false;
                println!("{host}{default}: signed out; run bit auth login {host}");
            }
            Some(c) => {
                let how = match c {
                    Credential::Device { .. } => "this device",
                    Credential::Token { .. } => "an access token",
                };
                match api::whoami(host, c.secret())? {
                    Some(user) => println!("{host}{default}: signed in as {user}, with {how}"),
                    None => {
                        ok = false;
                        println!(
                            "{host}{default}: the stored credential for {} no longer works; run bit auth login {host}",
                            entry.username
                        );
                    }
                }
            }
        }
    }
    Ok(ok)
}

pub fn logout(host: &str) -> Result<()> {
    if let Some(Credential::Device { refresh_token, .. }) = secrets::get(host)? {
        // Best effort: signing out locally must work even offline.
        let _ = api::revoke(host, &refresh_token);
    }
    secrets::delete(host)?;
    let _ = git_config(&["--unset-all", &helper_key(host)]);
    let mut all = Hosts::load()?;
    let was = all.hosts.remove(host);
    if all.default.as_deref() == Some(host) {
        all.default = all.hosts.keys().next().cloned();
    }
    all.save()?;
    match was {
        Some(e) => println!("Signed out {} from {host}", e.username),
        None => println!("Not signed in to {host}"),
    }
    Ok(())
}

/// git's credential helper protocol (`git help credential`): `get` prints a username and
/// password for a host bit is signed in to; `store` and `erase` are ignored, since bit manages
/// its own credentials.
pub fn git_credential(op: &str) -> Result<()> {
    let mut fields = std::collections::HashMap::new();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once('=') {
            fields.insert(k.to_owned(), v.to_owned());
        }
    }
    if op != "get" {
        return Ok(());
    }
    let (Some(protocol), Some(authority)) = (fields.get("protocol"), fields.get("host")) else {
        return Ok(());
    };
    let Ok(host) = hosts::normalise(&format!("{protocol}://{authority}")) else {
        return Ok(());
    };
    let all = Hosts::load()?;
    let Some(entry) = all.hosts.get(&host) else {
        return Ok(());
    };
    let Some(c) = fresh_credential(&host)? else {
        return Ok(());
    };
    let mut out = std::io::stdout().lock();
    writeln!(out, "username={}", entry.username)?;
    writeln!(out, "password={}", c.secret())?;
    Ok(())
}
