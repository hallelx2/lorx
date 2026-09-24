//! Reading SSH public keys people give the server (HAL-1485): the keys API, and the key a
//! device offers for signing when it is approved.
//!
//! Accepted: Ed25519, ECDSA (P-256, P-384, P-521), RSA of at least 3072 bits, and the
//! hardware-backed `sk-` forms of Ed25519 and ECDSA P-256. Anything that looks like a private
//! key is refused without being parsed further, kept or logged.

use ssh_key::{Algorithm, HashAlg, PublicKey};

/// The smallest RSA modulus accepted, in bits.
pub const MIN_RSA_BITS: usize = 3072;

/// A public key, checked and in canonical form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedKey {
    /// `<algorithm> <base64>`, with no comment.
    pub canonical: String,
    /// `SHA256:…`
    pub fingerprint: String,
    /// `ssh-ed25519`, `ecdsa-sha2-nistp256`, `ssh-rsa`, …
    pub algorithm: String,
    /// The key's own comment, if it had one (a suggested name).
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error(
        "That is a private key. Paste the public key instead: the .pub file, one line starting \
         with ssh-ed25519, ecdsa-sha2 or ssh-rsa. The private key was not stored."
    )]
    PrivateKey,
    #[error(
        "That is not an SSH public key. Paste one line starting with ssh-ed25519, ecdsa-sha2 or ssh-rsa."
    )]
    NotAKey,
    #[error("Paste one key at a time.")]
    SeveralKeys,
    #[error(
        "RSA keys must be at least 3072 bits; this one is {0}. An Ed25519 key is shorter and stronger: ssh-keygen -t ed25519"
    )]
    WeakRsa(usize),
    #[error("{0} keys are not accepted. Use an Ed25519, ECDSA or RSA key.")]
    Unsupported(String),
}

/// The headers private key formats start a line with: OpenSSH and PEM (PKCS#1, PKCS#8,
/// SEC1: `-----BEGIN … PRIVATE KEY-----`), SSH2 (`---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----`)
/// and PuTTY (`PuTTY-User-Key-File-N:`). Only whole header lines count: a public key's
/// free-text comment may say "private key" and still be a public key.
fn looks_private(text: &str) -> bool {
    text.lines().map(str::trim).any(|line| {
        let upper = line.to_ascii_uppercase();
        (upper.starts_with("-----BEGIN ") || upper.starts_with("---- BEGIN "))
            && upper.contains("PRIVATE KEY")
            || upper.starts_with("PUTTY-USER-KEY-FILE-")
    }) || ssh_key::PrivateKey::from_openssh(text.trim()).is_ok()
}

/// Parses and checks one public key in OpenSSH form.
pub fn parse(text: &str) -> Result<ParsedKey, KeyError> {
    if looks_private(text) {
        return Err(KeyError::PrivateKey);
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let line = match lines.as_slice() {
        [one] => *one,
        [] => return Err(KeyError::NotAKey),
        _ => return Err(KeyError::SeveralKeys),
    };
    let mut key = PublicKey::from_openssh(line).map_err(|_| KeyError::NotAKey)?;
    match key.algorithm() {
        Algorithm::Ed25519
        | Algorithm::Ecdsa { .. }
        | Algorithm::SkEd25519
        | Algorithm::SkEcdsaSha2NistP256 => {}
        Algorithm::Rsa { .. } => {
            let bits = key
                .key_data()
                .rsa()
                .map(|k| k.n.as_positive_bytes().map_or(0, |b| b.len() * 8))
                .unwrap_or(0);
            if bits < MIN_RSA_BITS {
                return Err(KeyError::WeakRsa(bits));
            }
        }
        other => return Err(KeyError::Unsupported(other.as_str().to_owned())),
    }
    let comment = key.comment().trim().to_owned();
    key.set_comment("");
    let canonical = key.to_openssh().map_err(|_| KeyError::NotAKey)?;
    Ok(ParsedKey {
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        algorithm: key.algorithm().as_str().to_owned(),
        canonical,
        comment,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ED: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl anna@laptop";

    #[test]
    fn a_public_key_is_read_in_canonical_form() {
        let k = parse(&format!("  {ED}\n")).unwrap();
        assert_eq!(
            k.canonical,
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
        );
        assert!(k.fingerprint.starts_with("SHA256:"));
        assert_eq!(k.algorithm, "ssh-ed25519");
        assert_eq!(k.comment, "anna@laptop");
    }

    #[test]
    fn a_comment_that_mentions_a_private_key_does_not_make_one() {
        let k = parse(&format!(
            "{} my private key laptop",
            &ED[..ED.rfind(' ').unwrap()]
        ));
        assert_eq!(k.unwrap().comment, "my private key laptop");
        let k = parse(&format!(
            "{} -----BEGIN PRIVATE KEY-----",
            &ED[..ED.rfind(' ').unwrap()]
        ));
        assert!(k.is_ok(), "only a line that starts with the header is one");
    }

    #[test]
    fn private_keys_are_refused_in_every_format() {
        for text in [
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----",
            "-----BEGIN PRIVATE KEY-----\nMC4CAQ\n-----END PRIVATE KEY-----",
            "-----BEGIN EC PRIVATE KEY-----\nMHcCAQ\n-----END EC PRIVATE KEY-----",
            "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none",
        ] {
            assert_eq!(parse(text), Err(KeyError::PrivateKey), "{text}");
        }
    }

    /// A fresh key pair from ssh-keygen: (private key text, public key line).
    fn keygen(kind: &str, bits: Option<u32>) -> (String, String) {
        keygen_as(kind, bits, None)
    }

    /// `format` is ssh-keygen's `-m`: `PEM` or `PKCS8` write the private key the old ways.
    fn keygen_as(kind: &str, bits: Option<u32>, format: Option<&str>) -> (String, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        let mut cmd = std::process::Command::new("ssh-keygen");
        cmd.args(["-q", "-t", kind, "-N", "", "-C", "test", "-f"])
            .arg(&path);
        if let Some(b) = bits {
            cmd.args(["-b", &b.to_string()]);
        }
        if let Some(m) = format {
            cmd.args(["-m", m]);
        }
        assert!(cmd.status().expect("ssh-keygen").success());
        (
            std::fs::read_to_string(&path).unwrap(),
            std::fs::read_to_string(path.with_extension("pub")).unwrap(),
        )
    }

    #[test]
    fn real_keys_of_every_accepted_kind_are_read_and_their_private_halves_refused() {
        for (kind, bits) in [
            ("ed25519", None),
            ("ecdsa", Some(256)),
            ("ecdsa", Some(384)),
            ("ecdsa", Some(521)),
            ("rsa", Some(3072)),
        ] {
            let (private, public) = keygen(kind, bits);
            let k = parse(&public).unwrap_or_else(|e| panic!("{kind} {bits:?}: {e}"));
            assert!(k.fingerprint.starts_with("SHA256:"));
            assert_eq!(parse(&private), Err(KeyError::PrivateKey), "{kind}");
        }
        // Private keys in the older formats other tools still write.
        for (kind, format) in [("rsa", "PEM"), ("rsa", "PKCS8"), ("ecdsa", "PEM")] {
            let (private, _) = keygen_as(kind, None, Some(format));
            assert_eq!(
                parse(&private),
                Err(KeyError::PrivateKey),
                "{kind} {format}"
            );
        }
    }

    #[test]
    fn junk_several_keys_and_weak_or_old_algorithms_are_refused() {
        assert_eq!(parse(""), Err(KeyError::NotAKey));
        assert_eq!(parse("ssh-ed25519 not-base64"), Err(KeyError::NotAKey));
        assert_eq!(parse(&format!("{ED}\n{ED}")), Err(KeyError::SeveralKeys));
        let (_, rsa2048) = keygen("rsa", Some(2048));
        assert_eq!(parse(&rsa2048), Err(KeyError::WeakRsa(2048)));
        // DSA, which OpenSSH itself no longer makes.
        use ssh_key::{
            Mpint,
            public::{DsaPublicKey, KeyData},
        };
        let n = |b: u8, len: usize| Mpint::from_positive_bytes(&vec![b; len]).unwrap();
        let dsa = PublicKey::new(
            KeyData::Dsa(DsaPublicKey {
                p: n(0x7f, 128),
                q: n(0x7f, 20),
                g: n(0x02, 128),
                y: n(0x03, 128),
            }),
            "",
        )
        .to_openssh()
        .unwrap();
        assert_eq!(parse(&dsa), Err(KeyError::Unsupported("ssh-dss".into())));
    }
}
