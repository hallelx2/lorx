//! Which Lorx hosts bit is signed in to, and who as. Non-secret: tokens live in the OS keychain
//! (see `secrets`), never here.
//!
//! Stored as JSON in `<config dir>/lorx/hosts.json`, e.g.
//! `{ "default": "https://lorx.dev", "hosts": { "https://lorx.dev": { "username": "anna" } } }`.

use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Hosts {
    pub default: Option<String>,
    #[serde(default)]
    pub hosts: BTreeMap<String, HostEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostEntry {
    pub username: String,
}

/// `<config dir>/lorx`, created on demand.
pub fn config_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("no configuration directory for this user")?;
    Ok(base.join("lorx"))
}

fn path() -> Result<PathBuf> {
    Ok(config_dir()?.join("hosts.json"))
}

impl Hosts {
    pub fn load() -> Result<Self> {
        match std::fs::read_to_string(path()?) {
            Ok(s) => serde_json::from_str(&s).context("reading hosts.json"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).context("reading hosts.json"),
        }
    }

    fn save(&self) -> Result<()> {
        let dir = config_dir()?;
        let tmp = dir.join(format!("hosts.json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path()?)?;
        Ok(())
    }

    /// Reads, changes and writes the hosts file under a lock, so two bits signing in at once
    /// cannot lose each other's host.
    pub fn update<R>(change: impl FnOnce(&mut Hosts) -> R) -> Result<R> {
        let dir = config_dir()?;
        std::fs::create_dir_all(&dir)?;
        let lock = std::fs::File::create(dir.join("hosts.lock"))?;
        lock.lock().context("waiting for another bit to finish")?;
        let mut hosts = Hosts::load()?;
        let out = change(&mut hosts);
        hosts.save()?;
        Ok(out)
    }
}

/// A host as the user typed it (`lorx.dev`, `https://lorx.dev/`, `http://localhost:4040`) as
/// a base URL: scheme, host and port, no trailing slash. A bare name means https.
pub fn normalise(host: &str) -> Result<String> {
    let host = host.trim().trim_end_matches('/');
    if host.is_empty() {
        bail!("no host given");
    }
    let with_scheme = if host.starts_with("http://") || host.starts_with("https://") {
        host.to_owned()
    } else {
        format!("https://{host}")
    };
    let with_scheme = with_scheme.to_ascii_lowercase();
    let (scheme, rest) = with_scheme.split_once("://").unwrap_or(("", ""));
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('@')
        || rest.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        bail!(
            "{host:?} is not a host: give a name like git.lorx.space or a URL like http://localhost:4040"
        );
    }
    // The scheme's default port is the same host: `lorx.dev:443` is `lorx.dev`.
    let rest = match (scheme, rest.rsplit_once(':')) {
        ("https", Some((h, "443"))) | ("http", Some((h, "80"))) => h,
        _ => rest,
    };
    if scheme == "http" && !is_loopback(rest) && std::env::var_os("LORX_INSECURE_HTTP").is_none() {
        bail!(
            "{host:?} uses plain http, which would send your token unencrypted. Use https (or set LORX_INSECURE_HTTP=1 if you really mean it)"
        );
    }
    Ok(format!("{scheme}://{rest}"))
}

/// localhost, 127.0.0.0/8 or ::1, with or without a port.
fn is_loopback(authority: &str) -> bool {
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.rsplit_once(':').map_or(authority, |(h, _)| h)
    };
    host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The public Lorx (lorx.space): where bit goes when nothing says otherwise.
pub const PUBLIC: &str = "https://git.lorx.space";

/// The local development server (`lorx serve` with its defaults). Reached with `--host` or
/// `LORX_HOST`, and matched against a checkout's remotes last.
pub const LOCAL: &str = "http://localhost:4040";

/// The host to use: given, or `LORX_HOST`, or the default from `bit auth login`, or the public
/// Lorx.
pub fn resolve(given: Option<&str>) -> Result<String> {
    let env = std::env::var("LORX_HOST").ok();
    let saved = if given.is_none() && env.as_deref().is_none_or(str::is_empty) {
        Hosts::load()?.default
    } else {
        None
    };
    choose(given, env.as_deref(), saved)
}

/// `resolve`'s order, on what it read.
fn choose(given: Option<&str>, env: Option<&str>, saved: Option<String>) -> Result<String> {
    if let Some(h) = given {
        return normalise(h);
    }
    if let Some(h) = env.filter(|h| !h.is_empty()) {
        return normalise(h);
    }
    Ok(saved.unwrap_or_else(|| PUBLIC.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{LOCAL, PUBLIC, choose, normalise};

    #[test]
    fn with_nothing_configured_bit_goes_to_the_public_lorx() {
        assert_eq!(choose(None, None, None).unwrap(), PUBLIC);
        assert_eq!(choose(None, Some(""), None).unwrap(), PUBLIC);
        // What you signed in to, then LORX_HOST, then --host, each over the one before.
        assert_eq!(
            choose(None, None, Some("https://lorx.dev".into())).unwrap(),
            "https://lorx.dev"
        );
        assert_eq!(
            choose(
                None,
                Some("http://localhost:4040"),
                Some("https://lorx.dev".into())
            )
            .unwrap(),
            LOCAL
        );
        assert_eq!(
            choose(Some("lorx.dev"), Some("http://localhost:4040"), None).unwrap(),
            "https://lorx.dev"
        );
    }

    #[test]
    fn hosts_normalise_to_base_urls() {
        assert_eq!(normalise("lorx.dev").unwrap(), "https://lorx.dev");
        assert_eq!(normalise("https://Lorx.dev/").unwrap(), "https://lorx.dev");
        assert_eq!(
            normalise("http://localhost:4040").unwrap(),
            "http://localhost:4040"
        );
        assert_eq!(
            normalise("http://127.0.0.1:9").unwrap(),
            "http://127.0.0.1:9"
        );
        assert_eq!(
            normalise("https://lorx.dev:443").unwrap(),
            "https://lorx.dev"
        );
        assert!(
            normalise("http://lorx.dev").is_err(),
            "no plain http off this machine"
        );
        assert!(normalise("https://lorx.dev/anna/app").is_err());
        assert!(normalise("https://user@lorx.dev").is_err());
        assert!(normalise("").is_err());
    }
}
