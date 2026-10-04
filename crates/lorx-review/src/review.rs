//! A review: a change's fact diff run past every detector, giving findings ordered most
//! severe first. Detectors read facts only, so this is the same in `bit review`, the server
//! and a Worker.

use serde::{Deserialize, Serialize};

use crate::{FACTS_VERSION, FactDiff, Finding};

/// What a detector can see. Later layers add the code graph and the repository's history here.
pub struct Context<'a> {
    pub diff: &'a FactDiff,
}

pub trait Detector: Sync {
    /// `builtin:<name>`: the rule its findings carry.
    fn id(&self) -> &'static str;
    fn detect(&self, cx: &Context) -> Vec<Finding>;
}

/// The built-in detectors, run on every review.
pub fn detectors() -> &'static [&'static dyn Detector] {
    &[]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub facts_version: u32,
    pub diff: FactDiff,
    /// Most severe first, then by file and line. One per id.
    pub findings: Vec<Finding>,
    /// Detectors that ran.
    pub detectors: Vec<String>,
}

/// Reviews a fact diff with the built-in detectors.
pub fn review(diff: FactDiff) -> Review {
    review_with(diff, detectors())
}

pub fn review_with(diff: FactDiff, detectors: &[&dyn Detector]) -> Review {
    let cx = Context { diff: &diff };
    let mut findings: Vec<Finding> = detectors.iter().flat_map(|d| d.detect(&cx)).collect();
    // One finding per id, the most severe kept.
    findings.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| b.severity.cmp(&a.severity)));
    findings.dedup_by(|later, kept| later.id == kept.id);
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.at.cmp(&b.at))
            .then_with(|| a.id.cmp(&b.id))
    });
    debug_assert!(findings.iter().all(|f| !f.evidence.is_empty()));
    Review {
        facts_version: FACTS_VERSION,
        diff,
        findings,
        detectors: detectors.iter().map(|d| d.id().to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Category, Evidence, FactKind, Location, Severity, facts};

    /// Reports every public API change, at a severity set by the test.
    struct ApiChanges(Severity);

    impl Detector for ApiChanges {
        fn id(&self) -> &'static str {
            "builtin:test-api"
        }
        fn detect(&self, cx: &Context) -> Vec<Finding> {
            cx.diff
                .changes(FactKind::PublicApi)
                .map(|(file, c)| {
                    Finding::new(
                        self.id(),
                        Category::Breaking,
                        self.0,
                        Location::new(&file.path, c.line_after),
                        &c.key,
                        format!("{} changed", c.key),
                        Evidence::FactChange {
                            kind: c.kind,
                            key: c.key.clone(),
                            before: Some(c.before.clone()),
                            after: Some(c.after.clone()),
                        },
                    )
                })
                .collect()
        }
    }

    fn diff() -> FactDiff {
        let a = facts("src/a.rs", b"pub fn f(x: u32) {}\npub fn g() {}\n");
        let b = facts("src/a.rs", b"pub fn f(x: u64) {}\npub fn g(y: u8) {}\n");
        FactDiff::new([(Some(&a), Some(&b))])
    }

    #[test]
    fn findings_are_ordered_and_deduplicated() {
        let r = review_with(
            diff(),
            &[&ApiChanges(Severity::Low), &ApiChanges(Severity::High)],
        );
        // Same subjects from two detectors with the same rule id: one finding each, the most
        // severe kept.
        assert_eq!(r.findings.len(), 2);
        assert!(r.findings.iter().all(|f| f.severity == Severity::High));
        assert_eq!(r.findings[0].at.line, 1);
        assert_eq!(r.detectors, ["builtin:test-api", "builtin:test-api"]);
    }

    #[test]
    fn no_detectors_no_findings() {
        let r = review(diff());
        assert!(r.findings.is_empty());
        assert_eq!(r.diff.files.len(), 1);
    }
}
