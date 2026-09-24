//! Commit and tag signatures (HAL-1485): the "Verified" badge.
//!
//! Two steps, split by where they can run:
//! - [`check`], in the blocking code-reading layer: is the object signed, in which format,
//!   and does an SSH signature verify against the key embedded in it? This needs only the
//!   object's bytes.
//! - [`resolve`], in the API layer: whose key is it? A signature is **verified** when it is a
//!   valid SSH signature in git's namespace, made with a key registered on this server for
//!   signing, whose account has the committer's (or tagger's) email address: one of its
//!   verified addresses, or its no-reply address.
//!
//! OpenPGP and X.509 signatures are recognised and reported as such, but not verified: Lorx
//! holds no GPG keys (yet).

use serde::{Deserialize, Serialize};
use ssh_key::{HashAlg, PublicKey, SshSig};
use utoipa::ToSchema;

use crate::state::AppState;

/// The namespace git signs commits and tags in (`git -c gpg.format=ssh`).
const GIT_NAMESPACE: &str = "git";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct SignatureOut {
    /// `ssh`, `openpgp` or `x509`
    pub format: String,
    /// The signature is valid, the key is registered for signing, and its account has the
    /// signer's email address.
    pub verified: bool,
    /// Why, in one word:
    /// - `valid`: verified;
    /// - `unknown_key`: a valid signature by a key no account here has;
    /// - `not_signing_key`: the key is registered for git over SSH only;
    /// - `email_mismatch`: the key's account does not have the committer's email address;
    /// - `bad_signature`: the signature does not match the commit (it was changed after
    ///   signing, or the signature was made for something else);
    /// - `unsupported_format`: OpenPGP or X.509, which Lorx does not verify yet;
    /// - `malformed`: the signature could not be read.
    pub reason: String,
    /// `SHA256:…`, for SSH signatures.
    pub key_fingerprint: Option<String>,
    /// The account that signed: set only when `verified`. A registered key alone does not
    /// name a signer, since nothing stops an account from registering someone else's public
    /// key; the committer's email address on that account does.
    pub signer: Option<String>,
    /// The email address the signature is checked against (the committer's or tagger's).
    #[serde(skip)]
    #[schema(ignore)]
    pub email: String,
}

impl SignatureOut {
    fn new(format: &str, reason: &str, fingerprint: Option<String>, email: &str) -> Self {
        SignatureOut {
            format: format.into(),
            verified: false,
            reason: reason.into(),
            key_fingerprint: fingerprint,
            signer: None,
            email: email.to_owned(),
        }
    }
}

/// Checks an object's signature as far as its bytes allow. `armored` is the signature as
/// stored in the object; `payload` the exact bytes it covers; `email` the committer's or
/// tagger's.
pub fn check(armored: &[u8], payload: &[u8], email: &str) -> SignatureOut {
    let text = String::from_utf8_lossy(armored);
    let text = text.trim();
    if text.starts_with("-----BEGIN PGP SIGNATURE-----") {
        return SignatureOut::new("openpgp", "unsupported_format", None, email);
    }
    if text.starts_with("-----BEGIN SIGNED MESSAGE-----") {
        return SignatureOut::new("x509", "unsupported_format", None, email);
    }
    if !text.starts_with("-----BEGIN SSH SIGNATURE-----") {
        return SignatureOut::new("ssh", "malformed", None, email);
    }
    let Ok(sig) = SshSig::from_pem(text) else {
        return SignatureOut::new("ssh", "malformed", None, email);
    };
    let key = PublicKey::from(sig.public_key().clone());
    let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
    // A signature made for another namespace (a file, an email) is not a git signature, even
    // over the same bytes.
    let ok = sig.namespace() == GIT_NAMESPACE && key.verify(GIT_NAMESPACE, payload, &sig).is_ok();
    SignatureOut::new(
        "ssh",
        if ok { "valid" } else { "bad_signature" },
        Some(fingerprint),
        email,
    )
}

/// Decides who signed: looks the keys up and checks the email addresses.
pub async fn resolve<'a>(
    state: &AppState,
    signatures: impl IntoIterator<Item = &'a mut SignatureOut>,
) -> Result<(), lorx_db::Error> {
    let mut pending: Vec<&mut SignatureOut> = signatures
        .into_iter()
        .filter(|s| s.reason == "valid" && s.key_fingerprint.is_some())
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let mut fingerprints: Vec<String> = pending
        .iter()
        .filter_map(|s| s.key_fingerprint.clone())
        .collect();
    fingerprints.sort();
    fingerprints.dedup();
    let keys = state.store.ssh_keys_by_fingerprints(&fingerprints).await?;
    // Each signer's username and addresses, looked up once.
    let mut accounts: std::collections::HashMap<String, Option<(String, Vec<String>)>> =
        std::collections::HashMap::new();
    for s in pending.iter_mut() {
        let fp = s.key_fingerprint.as_deref().unwrap_or_default();
        let Some(key) = keys.iter().find(|k| k.fingerprint == fp) else {
            s.reason = "unknown_key".into();
            continue;
        };
        if !accounts.contains_key(&key.user_id) {
            let found = match state.store.user_by_id(&key.user_id).await? {
                Some(u) => {
                    let mut addresses: Vec<String> = state
                        .store
                        .emails_of(&u.id)
                        .await?
                        .into_iter()
                        .filter(|e| e.verified_at.is_some())
                        .map(|e| e.address.to_lowercase())
                        .collect();
                    addresses.push(crate::repos::noreply_email(state, &u.username).to_lowercase());
                    Some((u.username, addresses))
                }
                None => None,
            };
            accounts.insert(key.user_id.clone(), found);
        }
        let Some(Some((username, addresses))) = accounts.get(&key.user_id) else {
            s.reason = "unknown_key".into();
            continue;
        };
        if !key.usage.signs() {
            s.reason = "not_signing_key".into();
        } else if !addresses.contains(&s.email.to_lowercase()) {
            s.reason = "email_mismatch".into();
        } else {
            s.verified = true;
            s.signer = Some(username.clone());
        }
    }
    Ok(())
}
