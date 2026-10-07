//! The review engine (HAL-2091 and the Lorx Review plan): turns a change into facts, compares
//! them, and (in later layers) flags what the facts show.
//!
//! This crate's core is pure: no async runtime, no filesystem, no network. Callers hand it
//! bytes and paths; it hands back facts. So the same code runs in `bit review`, in
//! `lorx-server`, and compiled to `wasm32-unknown-unknown` in a Cloudflare Worker.
//!
//! Layer 0 is here: [`facts`] reads one version of one file through its language pack
//! ([`lang`]), and [`FactDiff`] compares a change's two versions. Facts are a pure function of
//! a file's bytes, keyed by git's blob id, so a file that did not change is never read again.

pub mod detect;
pub mod diff;
pub mod fact;
pub mod finding;
pub mod graph;
pub mod lang;
pub mod report;
pub mod review;

pub use diff::{Changed, FactDiff, FileDiff, FileStatus};
pub use fact::{FACTS_VERSION, Fact, FactKind, FileFacts, MAX_FILE_BYTES, blob_id};
pub use finding::{Category, Evidence, Finding, Location, Patch, Severity};
pub use report::Report;
pub use review::{
    Context, Detector, Package, Repo, Review, RuleInfo, detectors, review, review_in, review_with,
    rules,
};

/// Everything known about one version of one file.
pub fn facts(path: &str, bytes: &[u8]) -> FileFacts {
    let mut out = FileFacts {
        path: path.to_string(),
        blob: blob_id(bytes),
        version: FACTS_VERSION,
        language: None,
        skipped: None,
        partial: false,
        facts: Vec::new(),
    };
    let Some(pack) = lang::pack_for(path) else {
        return out;
    };
    out.language = Some(pack.name().to_string());
    if bytes.len() > MAX_FILE_BYTES {
        out.skipped = Some(format!("larger than {MAX_FILE_BYTES} bytes"));
        return out;
    }
    let Ok(source) = std::str::from_utf8(bytes) else {
        out.skipped = Some("not UTF-8".into());
        return out;
    };
    let extracted = pack.extract(path, source);
    out.partial = extracted.partial;
    out.facts = fact::finish(extracted.facts);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_bytes_same_facts() {
        let src = include_bytes!("lang/rust.rs");
        let a = serde_json::to_string(&facts("crates/lorx-review/src/lang/rust.rs", src)).unwrap();
        let b = serde_json::to_string(&facts("crates/lorx-review/src/lang/rust.rs", src)).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn unknown_and_unreadable_files() {
        let f = facts("README.md", b"# hi");
        assert!(f.language.is_none() && f.facts.is_empty());
        let bad = facts("src/a.rs", &[0xff, 0xfe, 0x00]);
        assert_eq!(bad.skipped.as_deref(), Some("not UTF-8"));
    }
}
