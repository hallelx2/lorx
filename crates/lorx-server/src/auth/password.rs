//! Passwords: argon2id hashing (off the async threads), the policy, and the breached-password
//! check.

use std::{sync::OnceLock, time::Duration};

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use sha1::{Digest, Sha1};

pub const MIN_LEN: usize = 8;
pub const MAX_LEN: usize = 128;

/// Hashes with argon2id (the crate's defaults: m=19 MiB, t=2, p=1, OWASP's minimum profile).
pub async fn hash(password: &str) -> anyhow::Result<String> {
    let pw = password.to_owned();
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(pw.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("hashing failed: {e}"))
    })
    .await?
}

/// Checks a password against a stored PHC hash.
pub async fn verify(password: &str, stored: &str) -> bool {
    let (pw, stored) = (password.to_owned(), stored.to_owned());
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&stored)
            .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

/// Spends the same time as a real verification, for accounts that do not exist or have no
/// password, so response time does not reveal which emails are registered.
pub async fn verify_dummy(password: &str) {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let stored = match DUMMY.get() {
        Some(h) => h.clone(),
        None => {
            let h = hash("lorx dummy password for timing")
                .await
                .unwrap_or_default();
            DUMMY.get_or_init(|| h).clone()
        }
    };
    let _ = verify(password, &stored).await;
}

/// The policy, beyond length: not the username or the email. Returns a message for the form.
pub fn policy_error(password: &str, username: &str, email: &str) -> Option<&'static str> {
    let len = password.chars().count();
    if len < MIN_LEN {
        return Some("Use at least 8 characters.");
    }
    if len > MAX_LEN {
        return Some("Use at most 128 characters.");
    }
    let lower = password.to_lowercase();
    if lower == username.to_lowercase() || lower == email.trim().to_lowercase() {
        return Some("Your password can't be your username or email.");
    }
    None
}

/// Asks Have I Been Pwned whether the password appears in known breaches, with k-anonymity:
/// only the first 5 hex characters of its SHA-1 leave the server. Fails open (logs and returns
/// false) when the service cannot be reached within the timeout, so an outage there never
/// blocks sign-ups here.
pub async fn is_breached(http: &reqwest::Client, password: &str) -> bool {
    let digest = hex::encode_upper(Sha1::digest(password.as_bytes()));
    let (prefix, suffix) = digest.split_at(5);
    let res = http
        .get(format!("https://api.pwnedpasswords.com/range/{prefix}"))
        .header("Add-Padding", "true")
        .timeout(Duration::from_secs(3))
        .send()
        .await;
    let body = match res {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
        Ok(r) => {
            tracing::warn!(status = %r.status(), "breached-password check unavailable; allowing");
            return false;
        }
        Err(e) => {
            tracing::warn!(error = %e, "breached-password check unavailable; allowing");
            return false;
        }
    };
    range_contains(&body, suffix)
}

/// Whether a Pwned Passwords range response lists `suffix` with a non-zero count. Padding
/// entries (added by `Add-Padding: true`) have a count of 0 and do not count.
pub fn range_contains(body: &str, suffix: &str) -> bool {
    body.lines().any(|line| {
        let mut parts = line.trim().split(':');
        matches!((parts.next(), parts.next()), (Some(s), Some(n)) if s.eq_ignore_ascii_case(suffix) && n.trim() != "0")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hashes_verify_and_differ() {
        let a = hash("correct horse").await.unwrap();
        let b = hash("correct horse").await.unwrap();
        assert!(a.starts_with("$argon2id$"));
        assert_ne!(a, b, "salted");
        assert!(verify("correct horse", &a).await);
        assert!(!verify("wrong horse", &a).await);
        assert!(!verify("anything", "not a hash").await);
    }

    #[test]
    fn breach_ranges() {
        let body = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n00D4F6E8FA6EECAD2A3AA415EEC418D38EC:0\r\n011053FD0102E94D6AE2F8B83D76FAF94F6:13";
        assert!(range_contains(body, "011053fd0102e94d6ae2f8b83d76faf94f6"));
        assert!(
            !range_contains(body, "00D4F6E8FA6EECAD2A3AA415EEC418D38EC"),
            "padding has count 0"
        );
        assert!(!range_contains(body, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"));
    }

    #[test]
    fn policy() {
        assert!(policy_error("short", "u", "e@x.io").is_some());
        assert!(policy_error("annaokafor", "AnnaOkafor", "e@x.io").is_some());
        assert!(policy_error("anna@x.io", "u", "Anna@x.io").is_some());
        assert!(policy_error(&"x".repeat(129), "u", "e@x.io").is_some());
        assert!(policy_error("a sensible passphrase", "anna", "anna@x.io").is_none());
    }
}
