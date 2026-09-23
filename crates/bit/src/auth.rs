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

/// Server-supplied durations are trusted only this far (a day).
fn clamp_secs(secs: i64) -> i64 {
    secs.clamp(0, 86_400)
}

/// Server-supplied text without control characters (no terminal escapes), for printing.
fn printable(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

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
    // Only ever a web page: never a file, a program, or anything else a hostile server names.
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return;
    }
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
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() {
            bail!(
                "pipe the token in rather than typing it (it would show on screen): bit auth login {host} --with-token < token.txt"
            );
        }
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
    // Signing in again replaces this machine's previous sign-in: end that session too.
    if let Ok(Some(Credential::Device { refresh_token, .. })) = secrets::get(host) {
        let _ = api::revoke(host, &refresh_token);
    }
    secrets::set(host, &credential)?;
    Hosts::update(|all| {
        all.hosts.insert(
            host.clone(),
            HostEntry {
                username: username.clone(),
            },
        );
        if all.default.is_none() {
            all.default = Some(host.clone());
        }
    })?;
    configure_git(host)?;
    println!("Signed in as {username} on {host}");
    Ok(())
}

fn device_login(opts: &LoginOptions) -> Result<Credential> {
    let host = &opts.host;
    let key = signing_key(opts)?;
    let code = api::device_code(host, key.as_deref())?;
    println!(
        "! First copy your one-time code: {}",
        printable(&code.user_code)
    );
    println!("  Open {} and enter it.", printable(&code.verification_uri));
    let browser = !opts.no_browser && std::env::var_os("LORX_NO_BROWSER").is_none();
    if browser {
        open_browser(&code.verification_uri_complete);
    }
    println!("  Waiting for you to approve…");
    let _ = std::io::stdout().flush();
    let deadline = Instant::now() + Duration::from_secs(code.expires_in.min(3600));
    let mut interval = Duration::from_secs(code.interval.clamp(1, 60));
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
                    expires_at: Utc::now() + chrono::Duration::seconds(clamp_secs(t.expires_in)),
                    access_token: t.access_token,
                    refresh_token: t.refresh_token,
                });
            }
            TokenAnswer::Error(e) => match e.as_str() {
                "authorization_pending" => {}
                "slow_down" => {
                    interval = (interval + Duration::from_secs(5)).min(Duration::from_secs(60))
                }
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

/// Quotes a path for the shell git runs `!` helpers with.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// How git should run bit: plain `bit` when that is this very program on PATH (so upgrades that
/// move the binary keep working), otherwise its full path, quoted.
fn helper_command() -> Result<String> {
    let exe = std::env::current_exe().context("finding the bit executable")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(if cfg!(windows) { "bit.exe" } else { "bit" }))
            .find(|p| p.is_file())
    });
    if on_path
        .and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| p == exe)
    {
        return Ok("!bit auth git-credential".into());
    }
    Ok(format!(
        "!{} auth git-credential",
        shell_quote(&exe.to_string_lossy())
    ))
}

/// Registers bit as git's credential helper for `host` only: an empty value first clears any
/// helpers inherited for that URL, then bit.
fn configure_git(host: &str) -> Result<()> {
    let helper = helper_command()?;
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
    // The server rotates the refresh token as soon as it answers: make sure the new one can be
    // saved before asking, or a locked keychain would strand the device signed out.
    secrets::set(host, &c)
        .context("the OS keychain cannot be written, so the sign-in cannot be refreshed")?;
    match api::refresh(host, refresh_token)? {
        TokenAnswer::Tokens(t) => {
            let fresh = Credential::Device {
                expires_at: Utc::now() + chrono::Duration::seconds(clamp_secs(t.expires_in)),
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
        let credential = match fresh_credential(host) {
            Ok(c) => c,
            Err(e) => {
                ok = false;
                println!("{host}{default}: {e:#}");
                continue;
            }
        };
        match credential {
            None => {
                ok = false;
                println!("{host}{default}: signed out; run bit auth login {host}");
            }
            Some(c) => {
                let how = match c {
                    Credential::Device { .. } => "this device",
                    Credential::Token { .. } => "an access token",
                };
                match api::whoami(host, c.secret()) {
                    Err(e) => {
                        ok = false;
                        println!("{host}{default}: {e:#}");
                    }
                    Ok(Some(user)) => println!("{host}{default}: signed in as {user}, with {how}"),
                    Ok(None) => {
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
    // Every step runs even if an earlier one fails: signing out must not stop half way.
    if let Ok(Some(Credential::Device { refresh_token, .. })) = secrets::get(host) {
        // Best effort: signing out locally must work even offline.
        let _ = api::revoke(host, &refresh_token);
    }
    let forgotten = secrets::delete(host);
    let _ = git_config(&["--unset-all", &helper_key(host)]);
    let was = Hosts::update(|all| {
        let was = all.hosts.remove(host);
        if all.default.as_deref() == Some(host) {
            all.default = all.hosts.keys().next().cloned();
        }
        was
    })?;
    forgotten.context("removing the credential from the OS keychain")?;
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
    let foreign = helpers_after_bit(&host);
    if !foreign.is_empty() {
        // git hands a working credential to every helper after the one that supplied it, and
        // helpers such as `store` write it to disk in plain text. Refuse rather than leak.
        eprintln!(
            "bit: not giving git your {host} credential, because another credential helper comes after bit's and would receive it: {}. Remove that helper (for example `git config --global --unset-all credential.helper`), or scope it to other hosts.",
            foreign.join(", ")
        );
        return Ok(());
    }
    let Some(c) = fresh_credential(&host)? else {
        return Ok(());
    };
    let mut out = std::io::stdout().lock();
    writeln!(out, "username={}", entry.username)?;
    writeln!(out, "password={}", c.secret())?;
    Ok(())
}

/// Credential helpers that apply to `host` and come after bit's, in the order git runs them
/// (`value (file)`). git passes a credential that worked to every one of them, so any here would
/// receive the token.
fn helpers_after_bit(host: &str) -> Vec<String> {
    let Ok(out) = std::process::Command::new("git")
        .args([
            "config",
            "--show-origin",
            "--get-regexp",
            r"^credential\..*helper$",
        ])
        .output()
    else {
        return Vec::new();
    };
    let mut seen_bit = false;
    let mut after = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((origin, rest)) = line.split_once('\t') else {
            continue;
        };
        let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
        let applies = match key
            .strip_prefix("credential.")
            .and_then(|k| k.strip_suffix(".helper"))
        {
            None => key.eq_ignore_ascii_case("credential.helper"),
            Some(url) => url_applies(url, host),
        };
        if !applies {
            continue;
        }
        if value.contains("auth git-credential") {
            seen_bit = true;
            after.clear();
        } else if value.is_empty() {
            // An empty value clears the list so far: helpers before it (bit included) no longer
            // run, so nothing after it can receive bit's credential.
            seen_bit = false;
            after.clear();
        } else if seen_bit {
            after.push(format!("{value} ({})", origin.trim_start_matches("file:")));
        }
    }
    after
}

/// Whether a `credential.<url>.*` section applies to `host`: same scheme and host (git also
/// matches path prefixes, which never narrows a host-wide credential).
fn url_applies(url: &str, host: &str) -> bool {
    let base = match url.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}", rest.split('/').next().unwrap_or("")),
        None => format!("https://{}", url.split('/').next().unwrap_or("")),
    };
    hosts::normalise(&base).is_ok_and(|b| b == host)
}

#[cfg(test)]
mod tests {
    use super::{shell_quote, url_applies};

    #[test]
    fn helper_paths_are_quoted_for_the_shell() {
        assert_eq!(shell_quote("/usr/bin/bit"), "'/usr/bin/bit'");
        assert_eq!(shell_quote("/home/o'brien/bit"), "'/home/o'\\''brien/bit'");
    }

    #[test]
    fn credential_sections_match_by_scheme_and_host() {
        assert!(url_applies("https://lorx.dev", "https://lorx.dev"));
        assert!(url_applies(
            "https://lorx.dev/anna/app.git",
            "https://lorx.dev"
        ));
        assert!(url_applies("lorx.dev", "https://lorx.dev"));
        assert!(!url_applies("https://github.com", "https://lorx.dev"));
        assert!(!url_applies("http://127.0.0.1:1", "http://127.0.0.1:2"));
    }
}
