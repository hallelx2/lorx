//! Keeping secrets out of logs (HAL-1622): every line a job prints passes through a [`Masker`]
//! that replaces each of its secrets, as it is and in the forms a script most often prints it
//! in (base64, URL-encoded), with `***`. The runner masks before it sends a line, the server
//! masks again before it stores one, and `bit run` masks what it prints.

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};

/// What a masked secret is replaced with.
pub const MASK: &str = "***";

/// Values shorter than this are not masked: hiding every `a` or `42` in a log would hide the
/// log. Setting one warns about it (HAL-2342).
pub const MIN_MASKED_CHARS: usize = 4;

/// Replaces secrets in text.
#[derive(Default, Clone)]
pub struct Masker {
    /// Every form to replace, longest first, so a value inside a longer form is not masked
    /// half-way first. Wiped from memory when the masker goes.
    needles: Vec<zeroize::Zeroizing<String>>,
}

impl std::fmt::Debug for Masker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the values.
        write!(f, "Masker({} forms)", self.needles.len())
    }
}

impl Masker {
    /// A masker for `values`: each as it is, its lines (a multi-line secret prints a line at a
    /// time), base64 (standard and URL-safe, padded or not) and URL-encoded.
    pub fn new<S: AsRef<str>>(values: impl IntoIterator<Item = S>) -> Masker {
        let mut needles: Vec<zeroize::Zeroizing<String>> = Vec::new();
        let mut add = |s: String| {
            if s.chars().count() >= MIN_MASKED_CHARS && !needles.iter().any(|n| **n == s) {
                needles.push(zeroize::Zeroizing::new(s));
            }
        };
        for v in values {
            let v = v.as_ref();
            // Too short to mask as it is: none of its forms are either.
            if v.chars().count() < MIN_MASKED_CHARS {
                continue;
            }
            add(v.to_owned());
            for line in v.lines() {
                add(line.trim_end_matches('\r').to_owned());
            }
            for e in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
                add(e.encode(v));
                // `echo "$TOKEN" | base64` encodes it with its newline.
                add(e.encode(format!("{v}\n")));
            }
            add(url_encode(v));
        }
        needles.sort_by_key(|n| std::cmp::Reverse(n.len()));
        Masker { needles }
    }

    pub fn is_empty(&self) -> bool {
        self.needles.is_empty()
    }

    /// `text` with every form of every secret replaced by [`MASK`].
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for n in &self.needles {
            if out.contains(n.as_str()) {
                out = out.replace(n.as_str(), MASK);
            }
        }
        out
    }
}

/// Percent-encoding as a query string carries it: unreserved characters stay, everything else
/// is `%XX`.
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_masked_as_it_is_and_in_its_common_encodings() {
        let m = Masker::new(["s3cr3t/value+key"]);
        assert_eq!(m.mask("token=s3cr3t/value+key done"), "token=*** done");
        let b64 = STANDARD.encode("s3cr3t/value+key");
        assert_eq!(m.mask(&format!("auth: {b64}")), "auth: ***");
        let url = URL_SAFE_NO_PAD.encode("s3cr3t/value+key");
        assert_eq!(m.mask(&url), "***");
        assert_eq!(m.mask("q=s3cr3t%2Fvalue%2Bkey&x=1"), "q=***&x=1");
        // As `echo "$TOKEN" | base64` prints it, newline and all.
        let piped = STANDARD.encode("s3cr3t/value+key\n");
        assert_eq!(m.mask(&piped), "***");
        assert_eq!(m.mask("nothing here"), "nothing here");
        // Twice in a line: both.
        assert_eq!(m.mask("s3cr3t/value+key s3cr3t/value+key"), "*** ***");
    }

    #[test]
    fn a_multi_line_secret_is_masked_a_line_at_a_time() {
        let key = "-----BEGIN KEY-----\nAAAABBBBCCCC\n-----END KEY-----";
        let m = Masker::new([key]);
        assert_eq!(m.mask("AAAABBBBCCCC"), "***");
        assert_eq!(m.mask(key), "***");
    }

    #[test]
    fn short_values_are_not_masked_and_debug_shows_no_value() {
        let m = Masker::new(["abc", "longer-one"]);
        assert_eq!(m.mask("abc and longer-one"), "abc and ***");
        assert!(!format!("{m:?}").contains("longer-one"));
        assert!(Masker::new(["ab"]).is_empty());
    }
}
