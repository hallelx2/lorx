//! Secrets for actions (HAL-1622, HAL-2342): envelope encryption.
//!
//! - Each value is sealed (XChaCha20-Poly1305) with a data key of its own, made for it. Its
//!   associated data names its scope, owner and name, so a ciphertext moved to another secret
//!   does not open.
//! - Each data key is sealed with a key-encryption key (KEK) that never touches the database:
//!   `secrets.master_key_file`, 32 bytes, kept apart from the cookie key. The database alone
//!   never reveals a value.
//! - `secrets.previous_key_files` still open what older KEKs sealed while their data keys are
//!   re-sealed with the current one (rotation); a KEK is named by the first bytes of its hash.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, KeyInit, Payload},
};
use lorx_db::{SealedSecret, SecretScope};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// A key-encryption key: 32 bytes, named by the first 8 bytes of a SHA-256 of it.
pub struct Kek {
    id: String,
    cipher: XChaCha20Poly1305,
}

impl Kek {
    /// From a file holding 32 raw bytes, or 64 hex characters (a newline allowed).
    pub fn load(path: &Path) -> anyhow::Result<Kek> {
        let raw = std::fs::read(path)
            .with_context(|| format!("reading the secrets key {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(path)
                && meta.permissions().mode() & 0o077 != 0
            {
                tracing::warn!(path = %path.display(), "the secrets key can be read by other users: chmod 600 it");
            }
        }
        let raw = Zeroizing::new(raw);
        let text = Zeroizing::new(String::from_utf8_lossy(&raw).into_owned());
        let key: Zeroizing<Vec<u8>> = if let Ok(k) = hex::decode(text.trim())
            && k.len() == 32
        {
            Zeroizing::new(k)
        } else if raw.len() == 32 && !raw.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            // 32 raw bytes. Text of that length is refused: random bytes are almost never all
            // printable, so 32 printable characters are a short hex key or a passphrase, which
            // would hold far less than 256 bits.
            raw.clone()
        } else if raw.len() == 32 {
            bail!(
                "the secrets key {} is 32 characters of text, not 32 random bytes; make one with: openssl rand -hex 32",
                path.display()
            );
        } else {
            bail!(
                "the secrets key {} must be 32 bytes, or 64 hex characters (make one with: openssl rand -hex 32)",
                path.display()
            );
        };
        Ok(Kek::from_bytes(&key))
    }

    pub fn from_bytes(key: &[u8]) -> Kek {
        // Named by a hash kept apart from any other use of the key.
        let digest = Sha256::new()
            .chain_update(b"lorx-kek-id\0")
            .chain_update(key)
            .finalize();
        Kek {
            id: hex::encode(&digest[..8]),
            cipher: XChaCha20Poly1305::new_from_slice(key).expect("32 bytes"),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The KEKs this server holds: the current one, which seals, and older ones, which only open.
pub struct KeyRing {
    current: Kek,
    by_id: HashMap<String, usize>,
    previous: Vec<Kek>,
}

/// Why a secret could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("it was sealed with a key this server does not hold ({0})")]
    UnknownKek(String),
    #[error("it does not open: it was changed, or moved from another secret")]
    Tampered,
}

impl KeyRing {
    /// From `secrets.master_key_file` and `secrets.previous_key_files`. `None` when no key is
    /// configured: secrets cannot be set or delivered, and everything else runs.
    pub fn load(config: &crate::config::SecretsConfig) -> anyhow::Result<Option<KeyRing>> {
        let Some(current) = &config.master_key_file else {
            if !config.previous_key_files.is_empty() {
                bail!("secrets.previous_key_files is set without secrets.master_key_file");
            }
            return Ok(None);
        };
        let current = Kek::load(current)?;
        let mut previous = Vec::new();
        for p in &config.previous_key_files {
            previous.push(Kek::load(p)?);
        }
        Ok(Some(KeyRing::new(current, previous)))
    }

    pub fn new(current: Kek, previous: Vec<Kek>) -> KeyRing {
        let by_id = previous
            .iter()
            .enumerate()
            .map(|(i, k)| (k.id.clone(), i))
            .collect();
        KeyRing {
            current,
            by_id,
            previous,
        }
    }

    /// The current KEK's id: what newly sealed secrets record.
    pub fn current_id(&self) -> &str {
        &self.current.id
    }

    fn kek(&self, id: &str) -> Option<&Kek> {
        if id == self.current.id {
            Some(&self.current)
        } else {
            self.by_id.get(id).map(|&i| &self.previous[i])
        }
    }

    /// Seals `value` as the secret `name` of `scope`/`owner_id`.
    pub fn seal(
        &self,
        scope: SecretScope,
        owner_id: &str,
        name: &str,
        value: &[u8],
    ) -> SealedSecret {
        let aad = aad(scope, owner_id, name);
        let data_key = Zeroizing::new(<chacha20poly1305::Key as Generate>::generate());
        let cipher = XChaCha20Poly1305::new(&data_key);
        let nonce = XNonce::generate();
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: value,
                    aad: aad.as_bytes(),
                },
            )
            .expect("sealing never fails");
        SealedSecret {
            name: name.to_owned(),
            ciphertext: B64.encode(ciphertext),
            nonce: B64.encode(nonce),
            data_key: self.wrap(&self.current, &aad, &data_key),
            kek_id: self.current.id.clone(),
        }
    }

    /// Opens a sealed secret of `scope`/`owner_id`. The value is the caller's to keep out of
    /// logs and drop soon.
    pub fn open(
        &self,
        scope: SecretScope,
        owner_id: &str,
        sealed: &SealedSecret,
    ) -> Result<Zeroizing<Vec<u8>>, OpenError> {
        let aad = aad(scope, owner_id, &sealed.name);
        let kek = self
            .kek(&sealed.kek_id)
            .ok_or_else(|| OpenError::UnknownKek(sealed.kek_id.clone()))?;
        let data_key = unwrap(kek, &aad, &sealed.data_key)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(&data_key).map_err(|_| OpenError::Tampered)?;
        let nonce = B64.decode(&sealed.nonce).map_err(|_| OpenError::Tampered)?;
        let nonce = XNonce::try_from(nonce.as_slice()).map_err(|_| OpenError::Tampered)?;
        let ciphertext = B64
            .decode(&sealed.ciphertext)
            .map_err(|_| OpenError::Tampered)?;
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| OpenError::Tampered)
    }

    /// The data key of `sealed` sealed again with the current KEK (rotation). The value itself
    /// is not touched.
    pub fn reseal_key(
        &self,
        scope: SecretScope,
        owner_id: &str,
        sealed: &SealedSecret,
    ) -> Result<String, OpenError> {
        let aad = aad(scope, owner_id, &sealed.name);
        let kek = self
            .kek(&sealed.kek_id)
            .ok_or_else(|| OpenError::UnknownKek(sealed.kek_id.clone()))?;
        let data_key = unwrap(kek, &aad, &sealed.data_key)?;
        Ok(self.wrap(&self.current, &aad, &data_key))
    }

    fn wrap(&self, kek: &Kek, aad: &str, data_key: &[u8]) -> String {
        let nonce = XNonce::generate();
        let wrapped = kek
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: data_key,
                    aad: key_aad(aad).as_bytes(),
                },
            )
            .expect("sealing never fails");
        let mut out = nonce.to_vec();
        out.extend_from_slice(&wrapped);
        B64.encode(out)
    }
}

fn unwrap(kek: &Kek, aad: &str, data_key: &str) -> Result<Zeroizing<Vec<u8>>, OpenError> {
    let raw = B64.decode(data_key).map_err(|_| OpenError::Tampered)?;
    if raw.len() < 24 {
        return Err(OpenError::Tampered);
    }
    let (nonce, wrapped) = raw.split_at(24);
    let nonce = XNonce::try_from(nonce).map_err(|_| OpenError::Tampered)?;
    kek.cipher
        .decrypt(
            &nonce,
            Payload {
                msg: wrapped,
                aad: key_aad(aad).as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| OpenError::Tampered)
}

/// What a value is bound to: its scope, owner and name.
fn aad(scope: SecretScope, owner_id: &str, name: &str) -> String {
    format!("lorx-secret:{}:{owner_id}:{name}", scope.as_str())
}

/// What a value's data key is bound to: the same, marked as a key.
fn key_aad(aad: &str) -> String {
    format!("{aad}:data-key")
}

/// Whether `name` may name a secret: `A`–`Z`, `0`–`9` and `_`, not starting with a digit, at most
/// 64 characters, and not in Lorx's own `LORX_` namespace. `None` when it may; else why not.
pub fn invalid_name(name: &str) -> Option<&'static str> {
    if name.is_empty() || name.len() > 64 {
        return Some("A secret's name is 1 to 64 characters.");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        || name.starts_with(|c: char| c.is_ascii_digit())
    {
        return Some(
            "A secret's name is A–Z, 0–9 and _, and does not start with a digit, like DEPLOY_TOKEN.",
        );
    }
    if name.starts_with("LORX_") {
        return Some("Names starting with LORX_ are Lorx's own.");
    }
    None
}

/// The longest value a secret holds.
pub const MAX_VALUE_BYTES: usize = 48 * 1024;
/// Shorter values cannot be masked in logs without masking everything.
pub use lorx_actions::secrets::MIN_MASKED_CHARS;

/// What a job that names secrets is given (HAL-2343).
pub enum ForJob {
    /// Every name it asked for, opened.
    Values(std::collections::BTreeMap<String, Zeroizing<String>>),
    /// Names neither its repository nor its owner's account has.
    Missing(Vec<String>),
    /// This server has no key, so it keeps no secrets.
    NoKey,
}

/// Opens the secrets `names` for a job of `repo`: the repository's own first, then its owner's
/// account's, so a repository can override an account-wide one.
pub async fn for_job(
    state: &crate::state::AppState,
    repo: &lorx_core::Repo,
    names: &[String],
) -> anyhow::Result<ForJob> {
    if names.is_empty() {
        return Ok(ForJob::Values(Default::default()));
    }
    let Some(keys) = state.secret_keys.clone() else {
        return Ok(ForJob::NoKey);
    };
    let mut found: std::collections::BTreeMap<String, Zeroizing<String>> = Default::default();
    for (scope, owner) in [
        (SecretScope::Repo, repo.id.as_str()),
        (SecretScope::Account, repo.owner_id.as_str()),
    ] {
        let wanted: Vec<String> = names
            .iter()
            .filter(|n| !found.contains_key(*n))
            .cloned()
            .collect();
        for sealed in state.store.sealed_secrets(scope, owner, &wanted).await? {
            let value = keys
                .open(scope, owner, &sealed)
                .map_err(|e| anyhow::anyhow!("the secret {} does not open: {e}", sealed.name))?;
            let value = Zeroizing::new(String::from_utf8_lossy(&value).into_owned());
            found.insert(sealed.name, value);
        }
    }
    let missing: Vec<String> = names
        .iter()
        .filter(|n| !found.contains_key(*n))
        .cloned()
        .collect();
    Ok(if missing.is_empty() {
        ForJob::Values(found)
    } else {
        ForJob::Missing(missing)
    })
}

/// The maskers of the jobs running with secrets, by job id: what the server masks their log
/// lines and results with before storing them, as the runner already did before sending them.
#[derive(Default)]
pub struct JobMasks(
    std::sync::Mutex<std::collections::HashMap<String, lorx_actions::secrets::Masker>>,
);

impl JobMasks {
    pub fn set(&self, job: &str, masker: lorx_actions::secrets::Masker) {
        self.0
            .lock()
            .expect("never poisoned")
            .insert(job.to_owned(), masker);
    }

    pub fn get(&self, job: &str) -> Option<lorx_actions::secrets::Masker> {
        self.0.lock().expect("never poisoned").get(job).cloned()
    }

    pub fn forget(&self, job: &str) {
        self.0.lock().expect("never poisoned").remove(job);
    }
}

/// The masker for a running job: held since its lease, or (after a restart) made again from the
/// secrets its spec names. Empty for a job that names none.
pub async fn masker_for(
    state: &crate::state::AppState,
    job: &lorx_db::RunJob,
) -> anyhow::Result<lorx_actions::secrets::Masker> {
    if let Some(m) = state.job_masks.get(&job.id) {
        return Ok(m);
    }
    let names = serde_json::from_str::<lorx_actions::spec::JobSpec>(&job.spec)
        .map(|s| s.secrets)
        .unwrap_or_default();
    if names.is_empty() {
        return Ok(Default::default());
    }
    let Some(run) = state.store.run_by_id(&job.run_id).await? else {
        return Ok(Default::default());
    };
    let Some(repo) = state.store.repo_by_id(&run.repo_id).await? else {
        return Ok(Default::default());
    };
    let masker = match for_job(state, &repo, &names).await? {
        ForJob::Values(v) => lorx_actions::secrets::Masker::new(v.values().map(|s| s.as_str())),
        _ => Default::default(),
    };
    state.job_masks.set(&job.id, masker.clone());
    Ok(masker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring() -> KeyRing {
        KeyRing::new(Kek::from_bytes(&[7; 32]), Vec::new())
    }

    #[test]
    fn a_sealed_value_opens_only_where_it_was_sealed() {
        let r = ring();
        let s = r.seal(SecretScope::Repo, "repo1", "DEPLOY_TOKEN", b"hunter2-xyz");
        assert_eq!(
            r.open(SecretScope::Repo, "repo1", &s).unwrap().as_slice(),
            b"hunter2-xyz"
        );
        assert!(!s.ciphertext.contains("hunter2"));
        // Moved to another name, another repository, or another scope: it does not open.
        let mut moved = s.clone();
        moved.name = "OTHER".into();
        assert!(matches!(
            r.open(SecretScope::Repo, "repo1", &moved),
            Err(OpenError::Tampered)
        ));
        assert!(matches!(
            r.open(SecretScope::Repo, "repo2", &s),
            Err(OpenError::Tampered)
        ));
        assert!(matches!(
            r.open(SecretScope::Account, "repo1", &s),
            Err(OpenError::Tampered)
        ));
        // A changed byte: it does not open.
        let mut bad = s.clone();
        let mut ct = B64.decode(&bad.ciphertext).unwrap();
        ct[0] ^= 1;
        bad.ciphertext = B64.encode(ct);
        assert!(matches!(
            r.open(SecretScope::Repo, "repo1", &bad),
            Err(OpenError::Tampered)
        ));
    }

    #[test]
    fn two_seals_of_one_value_share_nothing() {
        let r = ring();
        let a = r.seal(SecretScope::Repo, "r", "A", b"same value");
        let b = r.seal(SecretScope::Repo, "r", "A", b"same value");
        assert_ne!(a.ciphertext, b.ciphertext);
        assert_ne!(a.data_key, b.data_key);
        assert_ne!(a.nonce, b.nonce);
    }

    #[test]
    fn rotating_the_kek_keeps_every_secret_readable() {
        let old = KeyRing::new(Kek::from_bytes(&[1; 32]), Vec::new());
        let s = old.seal(SecretScope::Account, "u", "TOKEN", b"value");
        let new = KeyRing::new(Kek::from_bytes(&[2; 32]), vec![Kek::from_bytes(&[1; 32])]);
        // Still opens with the old key held as a previous one.
        assert_eq!(
            new.open(SecretScope::Account, "u", &s).unwrap().as_slice(),
            b"value"
        );
        // Re-sealed with the new key, it opens with only the new one.
        let mut moved = s.clone();
        moved.data_key = new.reseal_key(SecretScope::Account, "u", &s).unwrap();
        moved.kek_id = new.current_id().to_owned();
        let only_new = KeyRing::new(Kek::from_bytes(&[2; 32]), Vec::new());
        assert_eq!(
            only_new
                .open(SecretScope::Account, "u", &moved)
                .unwrap()
                .as_slice(),
            b"value"
        );
        // And the old ciphertext under the old key is refused by a ring without it.
        assert!(matches!(
            only_new.open(SecretScope::Account, "u", &s),
            Err(OpenError::UnknownKek(_))
        ));
    }

    #[test]
    fn names_are_checked() {
        assert_eq!(invalid_name("DEPLOY_TOKEN"), None);
        assert_eq!(invalid_name("_X1"), None);
        assert!(invalid_name("").is_some());
        assert!(invalid_name("deploy").is_some());
        assert!(invalid_name("1TOKEN").is_some());
        assert!(invalid_name("LORX_BASE").is_some());
        assert!(invalid_name(&"A".repeat(65)).is_some());
    }

    #[test]
    fn a_key_file_is_raw_or_hex_and_32_bytes() {
        let dir = std::env::temp_dir().join(format!("lorx-kek-{}", lorx_db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("raw");
        std::fs::write(&raw, [9u8; 32]).unwrap();
        let hexed = dir.join("hex");
        std::fs::write(&hexed, format!("{}\n", hex::encode([9u8; 32]))).unwrap();
        let short = dir.join("short");
        std::fs::write(&short, b"too short").unwrap();
        // 32 characters of text (a 16-byte hex key, or a passphrase): refused.
        let text = dir.join("text");
        std::fs::write(&text, hex::encode([9u8; 16])).unwrap();
        assert!(format!("{:#}", Kek::load(&text).err().unwrap()).contains("32 characters of text"));
        assert_eq!(
            Kek::load(&raw).unwrap().id(),
            Kek::load(&hexed).unwrap().id()
        );
        assert!(Kek::load(&short).is_err());
        assert!(Kek::load(&dir.join("missing")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
