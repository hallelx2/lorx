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

    pub fn save(&self) -> Result<()> {
        let dir = config_dir()?;
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("hosts.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path()?)?;
        Ok(())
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
    let rest = with_scheme.split_once("://").map(|(_, r)| r).unwrap_or("");
    if rest.is_empty() || rest.contains('/') || rest.contains('@') {
        bail!(
            "{host:?} is not a host: give a name like lorx.dev or a URL like http://localhost:4040"
        );
    }
    Ok(with_scheme.to_ascii_lowercase())
}

/// The host to use: given, or `LORX_HOST`, or the default from `bit auth login`, or the local
/// development server.
pub fn resolve(given: Option<&str>) -> Result<String> {
    if let Some(h) = given {
        return normalise(h);
    }
    if let Ok(h) = std::env::var("LORX_HOST")
        && !h.is_empty()
    {
        return normalise(&h);
    }
    if let Some(h) = Hosts::load()?.default {
        return Ok(h);
    }
    Ok("http://localhost:4040".into())
}

#[cfg(test)]
mod tests {
    use super::normalise;

    #[test]
    fn hosts_normalise_to_base_urls() {
        assert_eq!(normalise("lorx.dev").unwrap(), "https://lorx.dev");
        assert_eq!(normalise("https://Lorx.dev/").unwrap(), "https://lorx.dev");
        assert_eq!(
            normalise("http://localhost:4040").unwrap(),
            "http://localhost:4040"
        );
        assert!(normalise("https://lorx.dev/anna/app").is_err());
        assert!(normalise("https://user@lorx.dev").is_err());
        assert!(normalise("").is_err());
    }
}
