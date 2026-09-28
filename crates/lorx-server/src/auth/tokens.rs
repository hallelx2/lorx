//! Secrets the server hands out. Only their SHA-256 is ever stored, so a database leak does not
//! leak live sessions, codes or reset links.

use base64::Engine as _;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// 32 random bytes, URL-safe base64 without padding (43 characters).
pub fn random_token() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// A six-digit code, uniformly distributed, zero-padded.
pub fn six_digit_code() -> String {
    // Rejection sampling keeps every code equally likely.
    loop {
        let n = rand::random::<u32>();
        if n < u32::MAX - (u32::MAX % 1_000_000) {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

/// The kinds of long secret Lorx issues. Every one reads `lorx_<kind>_<30 random><6 checksum>`
/// (base62), so one secret-scanner rule (`lorx_[a-z]+_[0-9A-Za-z]{36}`) catches them all, and a
/// typo or truncation is rejected from the checksum without touching the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    /// Personal access token.
    Pat,
    /// Short-lived access token from the device flow (HAL-1480).
    Access,
    /// Refresh token from the device flow (HAL-1480).
    Refresh,
    /// One-time token that registers a runner, for an hour (HAL-1612).
    RunnerRegistration,
    /// A runner's own credential (HAL-1612).
    Runner,
    /// A leased job's read access to its repository's code, while it runs (HAL-1612).
    Job,
}

impl SecretKind {
    pub fn prefix(self) -> &'static str {
        match self {
            SecretKind::Pat => "lorx_pat_",
            SecretKind::Access => "lorx_at_",
            SecretKind::Refresh => "lorx_rt_",
            SecretKind::RunnerRegistration => "lorx_rr_",
            SecretKind::Runner => "lorx_rc_",
            SecretKind::Job => "lorx_jt_",
        }
    }

    fn all() -> [SecretKind; 6] {
        [
            SecretKind::Pat,
            SecretKind::Access,
            SecretKind::Refresh,
            SecretKind::RunnerRegistration,
            SecretKind::Runner,
            SecretKind::Job,
        ]
    }
}

const BASE62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const RANDOM_LEN: usize = 30;
const CHECKSUM_LEN: usize = 6;

fn base62_fixed(mut n: u64, len: usize) -> String {
    let mut out = vec![b'0'; len];
    for slot in out.iter_mut().rev() {
        *slot = BASE62[(n % 62) as usize];
        n /= 62;
    }
    String::from_utf8(out).expect("ascii")
}

fn checksum(body: &str) -> String {
    base62_fixed(u64::from(crc32fast::hash(body.as_bytes())), CHECKSUM_LEN)
}

/// A new secret of `kind`: 30 base62 characters of randomness (about 178 bits) and a CRC32
/// checksum.
pub fn new_secret(kind: SecretKind) -> String {
    let body: String = (0..RANDOM_LEN)
        .map(|_| {
            // Rejection sampling keeps every character equally likely.
            loop {
                let b = rand::random::<u8>();
                if b < 248 {
                    return BASE62[(b % 62) as usize] as char;
                }
            }
        })
        .collect();
    let sum = checksum(&body);
    format!("{}{body}{sum}", kind.prefix())
}

/// The kind of a well-formed secret with a valid checksum; `None` for anything else.
pub fn parse_secret(s: &str) -> Option<SecretKind> {
    let kind = SecretKind::all()
        .into_iter()
        .find(|k| s.starts_with(k.prefix()))?;
    let rest = &s[kind.prefix().len()..];
    if rest.len() != RANDOM_LEN + CHECKSUM_LEN || !rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let (body, sum) = rest.split_at(RANDOM_LEN);
    constant_time_eq(&checksum(body), sum).then_some(kind)
}

/// The last four characters, which lists show so people can tell tokens apart.
pub fn last4(secret: &str) -> String {
    secret[secret.len().saturating_sub(4)..].to_owned()
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_six_digits() {
        for _ in 0..1000 {
            let c = super::six_digit_code();
            assert_eq!(c.len(), 6);
            assert!(c.chars().all(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn secrets_carry_their_kind_and_a_checksum() {
        use super::*;
        for kind in SecretKind::all() {
            let s = new_secret(kind);
            assert!(s.starts_with(kind.prefix()));
            assert_eq!(s.len(), kind.prefix().len() + 36);
            assert_eq!(parse_secret(&s), Some(kind));
            // Any single-character change breaks the checksum.
            let mut bytes = s.clone().into_bytes();
            let i = kind.prefix().len() + 5;
            bytes[i] = if bytes[i] == b'a' { b'b' } else { b'a' };
            assert_eq!(parse_secret(&String::from_utf8(bytes).unwrap()), None);
            assert_eq!(parse_secret(&s[..s.len() - 1]), None, "truncated");
        }
        assert_eq!(parse_secret("lorx_pat_"), None);
        assert_eq!(
            parse_secret("ghp_abcdefghijklmnopqrstuvwxyz0123456789"),
            None
        );
        let s = new_secret(SecretKind::Pat);
        assert_eq!(last4(&s), &s[s.len() - 4..]);
    }

    #[test]
    fn tokens_are_unique_and_url_safe() {
        let (a, b) = (super::random_token(), super::random_token());
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
    }
}
