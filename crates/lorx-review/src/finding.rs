//! Findings: what review reports, from every layer (built-in detectors, existing tools, custom
//! rules, history, AI) in one shape. A finding cannot be made without evidence.

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::fact::FactKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn parse(s: &str) -> Option<Severity> {
        Some(match s {
            "info" => Severity::Info,
            "low" => Severity::Low,
            "medium" => Severity::Medium,
            "high" => Severity::High,
            "critical" => Severity::Critical,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
            Severity::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Something other code depends on changed: API, route, schema, wire type.
    Breaking,
    /// Sensitive data reaching logs, errors or responses; queries without a tenant filter.
    DataLeak,
    Security,
    /// Algorithmic cost, N+1 queries, measured slowdowns.
    Efficiency,
    /// A project's own rules and contract packs.
    Convention,
    Correctness,
    /// Changed behaviour without a test, or a test that no longer tests it.
    Testing,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Breaking => "breaking",
            Category::DataLeak => "data-leak",
            Category::Security => "security",
            Category::Efficiency => "efficiency",
            Category::Convention => "convention",
            Category::Correctness => "correctness",
            Category::Testing => "testing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Location {
    pub path: String,
    /// 1-based; 0 when the finding is about the file as a whole.
    pub line: u32,
}

impl Location {
    pub fn new(path: impl Into<String>, line: u32) -> Location {
        Location {
            path: path.into(),
            line,
        }
    }
}

/// Why a finding is true, in a form that can be checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Evidence {
    /// A fact that changed (or appeared, or went), before and after.
    FactChange {
        kind: FactKind,
        key: String,
        before: Option<String>,
        after: Option<String>,
    },
    /// Code as it stands at a place.
    Code { at: Location, text: String },
    /// A path data takes, source to sink.
    Flow { steps: Vec<Location> },
    /// Places that use what changed.
    Users { at: Vec<Location> },
    /// A test that fails because of the problem.
    FailingTest { name: String, output: String },
    /// A measurement: base and head, with the interval the difference lies in.
    Measurement {
        metric: String,
        base: f64,
        head: f64,
        interval: Option<(f64, f64)>,
    },
    /// An existing tool's result (clippy, cargo-semver-checks, ...).
    Tool {
        tool: String,
        rule: String,
        message: String,
    },
    /// What the repository's review history says.
    History { note: String },
}

/// A suggested change, as a unified diff. `verified` is set once CI has run it: a fix is only
/// offered as one when it is `Some(true)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Patch {
    pub diff: String,
    pub verified: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Finding {
    /// Stable across runs and reformatting: the rule, the file and what the finding is about.
    pub id: String,
    /// `builtin:<detector>`, `rule:<id>@<version>`, `tool:<tool>/<rule>` or `ai:<model>`.
    pub rule: String,
    pub category: Category,
    pub severity: Severity,
    pub at: Location,
    pub message: String,
    /// Never empty.
    pub evidence: Vec<Evidence>,
    pub fix: Option<Patch>,
}

impl Finding {
    /// A finding about `anchor` (a fact key, a symbol: whatever identifies its subject in the
    /// file, so its id survives the code moving), with its first piece of evidence.
    pub fn new(
        rule: impl Into<String>,
        category: Category,
        severity: Severity,
        at: Location,
        anchor: &str,
        message: impl Into<String>,
        evidence: Evidence,
    ) -> Finding {
        let rule = rule.into();
        let mut h = Sha1::new();
        for part in [rule.as_str(), at.path.as_str(), anchor] {
            h.update(part.as_bytes());
            h.update([0]);
        }
        Finding {
            id: hex::encode(&h.finalize()[..8]),
            rule,
            category,
            severity,
            at,
            message: message.into(),
            evidence: vec![evidence],
            fix: None,
        }
    }

    pub fn with(mut self, evidence: Evidence) -> Finding {
        self.evidence.push(evidence);
        self
    }

    pub fn with_fix(mut self, diff: impl Into<String>) -> Finding {
        self.fix = Some(Patch {
            diff: diff.into(),
            verified: None,
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(path: &str, line: u32, anchor: &str) -> Finding {
        Finding::new(
            "builtin:test",
            Category::Breaking,
            Severity::High,
            Location::new(path, line),
            anchor,
            "m",
            Evidence::History { note: "n".into() },
        )
    }

    #[test]
    fn ids_follow_the_subject_not_the_line() {
        assert_eq!(
            finding("a.rs", 3, "x::f").id,
            finding("a.rs", 90, "x::f").id
        );
        assert_ne!(finding("a.rs", 3, "x::f").id, finding("a.rs", 3, "x::g").id);
        assert_ne!(finding("a.rs", 3, "x::f").id, finding("b.rs", 3, "x::f").id);
        assert_eq!(finding("a.rs", 3, "x::f").id.len(), 16);
    }

    #[test]
    fn severities_order_and_round_trip() {
        assert!(Severity::Critical > Severity::High && Severity::Low > Severity::Info);
        for s in ["info", "low", "medium", "high", "critical"] {
            assert_eq!(Severity::parse(s).unwrap().as_str(), s);
        }
        assert!(Severity::parse("severe").is_none());
    }
}
