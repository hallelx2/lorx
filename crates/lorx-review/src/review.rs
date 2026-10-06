//! A review: a change's fact diff run past every detector, giving findings ordered most
//! severe first. Detectors read facts only, so this is the same in `bit review`, the server
//! and a Worker.

use serde::{Deserialize, Serialize};

use crate::{FACTS_VERSION, FactDiff, FileFacts, Finding};

/// A package (a Cargo crate, an npm package) the changed files belong to, and whether anything
/// outside the repository can depend on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Package {
    /// The directory holding its manifest, relative to the repository root (`""` for the root).
    pub root: String,
    pub name: String,
    /// Marked as never published (`publish = false`, `"private": true`): only code in this
    /// repository uses it, and the compiler or type checker already finds every use.
    pub internal: bool,
}

/// What a caller knows about the repository beyond the diff. Empty is fine: detectors then
/// assume the most cautious case.
#[derive(Default, Clone, Copy)]
pub struct Repo<'a> {
    /// The new version of every changed file.
    pub heads: &'a [FileFacts],
    pub packages: &'a [Package],
}

/// What a detector can see. Later layers add the code graph and the repository's history here.
pub struct Context<'a> {
    pub diff: &'a FactDiff,
    pub repo: Repo<'a>,
}

impl Context<'_> {
    /// The package a path belongs to: the one with the longest root containing it.
    pub fn package_of(&self, path: &str) -> Option<&Package> {
        self.repo
            .packages
            .iter()
            .filter(|p| {
                p.root.is_empty()
                    || path
                        .strip_prefix(p.root.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .max_by_key(|p| p.root.len())
    }

    /// The new version of a changed file.
    pub fn head(&self, path: &str) -> Option<&FileFacts> {
        self.repo.heads.iter().find(|f| f.path == path)
    }
}

pub trait Detector: Sync {
    /// `builtin:<name>`: the rule its findings carry.
    fn id(&self) -> &'static str;
    /// Every rule its findings can carry, for the catalog people read (`/review/rules`). A
    /// finding whose rule isn't listed here is a bug: the corpus test checks it.
    fn rules(&self) -> &'static [RuleInfo];
    fn detect(&self, cx: &Context) -> Vec<Finding>;
}

/// One rule a detector reports: what the catalog shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct RuleInfo {
    /// The rule findings carry: `builtin:data-leak/no-secrets-in-logs`.
    pub id: &'static str,
    pub category: crate::Category,
    /// The most severe it reports. Findings can be milder (less certain, internal code, tests).
    pub severity: crate::Severity,
    /// What it looks for, in one sentence.
    pub summary: &'static str,
}

/// Every built-in rule, in detector order.
pub fn rules() -> Vec<RuleInfo> {
    detectors()
        .iter()
        .flat_map(|d| d.rules().iter().copied())
        .collect()
}

/// The built-in detectors, run on every review.
pub fn detectors() -> &'static [&'static dyn Detector] {
    use crate::detect::{breaking, flow};
    &[
        &breaking::PublicApi,
        &breaking::Routes,
        &breaking::ApiFields,
        &breaking::Migrations,
        &flow::DataLeaks,
        &flow::Security,
        &flow::Efficiency,
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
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
    review_in(diff, Repo::default(), detectors())
}

pub fn review_with(diff: FactDiff, detectors: &[&dyn Detector]) -> Review {
    review_in(diff, Repo::default(), detectors)
}

/// Reviews a fact diff knowing more about the repository (`bit review`, the server).
pub fn review_in(diff: FactDiff, repo: Repo, detectors: &[&dyn Detector]) -> Review {
    let cx = Context { diff: &diff, repo };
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
        fn rules(&self) -> &'static [RuleInfo] {
            &[]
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
        let r = review_with(diff(), &[]);
        assert!(r.findings.is_empty());
        assert_eq!(r.diff.files.len(), 1);
    }

    #[test]
    fn the_built_in_detectors_run_by_default() {
        let r = review(diff());
        assert_eq!(r.findings.len(), 2, "{:?}", r.findings);
        assert!(
            r.detectors
                .iter()
                .any(|d| d == "builtin:breaking/public-api")
        );
    }
}
