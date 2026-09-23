//! Where bit keeps credentials: the OS keychain (Keychain on macOS, Credential Manager on
//! Windows, the Secret Service on Linux). Never a plain file.
//!
//! Tests need credentials shared across processes (git runs bit as its credential helper), which
//! an OS keychain on a test machine cannot promise. Debug builds therefore honour
//! `LORX_TEST_KEYRING_DIR`, a directory of files standing in for the keychain. Release builds
//! do not contain that code at all.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// What bit holds for one host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Credential {
    /// From `bit auth login` (the device flow): an access token and a refresh token.
    Device {
        access_token: String,
        refresh_token: String,
        expires_at: chrono::DateTime<chrono::Utc>,
    },
    /// A personal access token pasted with `bit auth login --with-token`.
    Token { token: String },
}

impl Credential {
    pub fn secret(&self) -> &str {
        match self {
            Credential::Device { access_token, .. } => access_token,
            Credential::Token { token } => token,
        }
    }
}

const SERVICE: &str = "lorx";

#[cfg(debug_assertions)]
fn test_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LORX_TEST_KEYRING_DIR").map(std::path::PathBuf::from)
}

#[cfg(debug_assertions)]
fn test_file(dir: &std::path::Path, host: &str) -> std::path::PathBuf {
    use sha2::Digest;
    dir.join(hex::encode(sha2::Sha256::digest(host.as_bytes())))
}

pub fn get(host: &str) -> Result<Option<Credential>> {
    #[cfg(debug_assertions)]
    if let Some(dir) = test_dir() {
        return match std::fs::read_to_string(test_file(&dir, host)) {
            Ok(s) => Ok(Some(serde_json::from_str(&s)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        };
    }
    let entry = keyring::Entry::new(SERVICE, host).context("opening the OS keychain")?;
    match entry.get_password() {
        Ok(s) => Ok(Some(
            serde_json::from_str(&s).context("reading the stored credential")?,
        )),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e).context("reading the OS keychain"),
    }
}

pub fn set(host: &str, c: &Credential) -> Result<()> {
    let value = serde_json::to_string(c)?;
    #[cfg(debug_assertions)]
    if let Some(dir) = test_dir() {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(test_file(&dir, host), value)?;
        return Ok(());
    }
    keyring::Entry::new(SERVICE, host)
        .context("opening the OS keychain")?
        .set_password(&value)
        .context("saving to the OS keychain (on Linux this needs a Secret Service, such as GNOME Keyring or KWallet)")
}

pub fn delete(host: &str) -> Result<()> {
    #[cfg(debug_assertions)]
    if let Some(dir) = test_dir() {
        return match std::fs::remove_file(test_file(&dir, host)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    match keyring::Entry::new(SERVICE, host)
        .context("opening the OS keychain")?
        .delete_credential()
    {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e).context("removing from the OS keychain"),
    }
}
