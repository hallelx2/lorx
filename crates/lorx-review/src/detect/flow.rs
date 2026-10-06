//! Data leaks, security and efficiency (HAL-2094): sensitive values reaching logs, errors and
//! responses; credentials written in code; SQL and shell commands built by formatting; round
//! trips and quadratic loops. Each reports what a change adds, not what was already there.

use crate::review::RuleInfo;
use serde_json::Value;

use crate::{
    Category, Context, Detector, Evidence, Fact, FactKind, FileDiff, Finding, Location, Severity,
    lang::flow::{call_leaf, redact_line, words},
};

/// Whether a fact is about test code: a `tests` module, a `tests/` directory, a `*.test.ts`,
/// or an end-to-end, stub or fixture script. A fake token or a formatted query there is the
/// test doing its job.
fn in_test_code(path: &str, key: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let file = p.rsplit('/').next().unwrap_or(&p);
    key.contains("::tests::")
        || key.contains("::test::")
        || p.starts_with("tests/")
        || p.contains("/tests/")
        || p.contains("/__tests__/")
        || p.contains("/fixtures/")
        || file.contains(".test.")
        || file.contains(".spec.")
        || file.starts_with("e2e")
        || file.contains("stub")
        || file.contains("mock")
}

/// Findings in test code are worth a look, never a block.
fn soften(mut f: Finding, path: &str, key: &str) -> Finding {
    if in_test_code(path, key) && f.severity > Severity::Low {
        f.severity = Severity::Low;
        f.message
            .push_str(" (This is test code: if the value is real, still remove it.)");
    }
    f
}

/// The function a fact's key names: `crate::a::f` from `crate::a::f -> log! token`.
fn owner(key: &str) -> &str {
    key.split(" -> ")
        .next()
        .unwrap_or(key)
        .split('#')
        .next()
        .unwrap_or(key)
}

/// The facts of a kind a change adds to a file, sure ones first and then the ones a partly
/// parsed base may have hidden.
fn new_facts(file: &FileDiff, kind: FactKind) -> impl Iterator<Item = (&Fact, bool)> {
    file.added
        .iter()
        .filter(move |f| f.kind == kind)
        .map(|f| (f, true))
        .chain(
            file.possibly_added
                .iter()
                .filter(move |f| f.kind == kind)
                .map(|f| (f, false)),
        )
}

/// A one-line unified diff, which `git apply` takes.
/// A unified diff replacing one line, with the lines around it as context (`git apply` takes
/// no hunk without context unless told to).
pub fn line_patch(
    path: &str,
    line: u32,
    old: &str,
    new: &str,
    before: Option<&str>,
    after: Option<&str>,
) -> String {
    let start = if before.is_some() { line - 1 } else { line };
    let count = 1 + u32::from(before.is_some()) + u32::from(after.is_some());
    let mut out = format!("--- a/{path}\n+++ b/{path}\n@@ -{start},{count} +{start},{count} @@\n");
    if let Some(b) = before {
        out.push_str(&format!(" {b}\n"));
    }
    out.push_str(&format!("-{old}\n+{new}\n"));
    if let Some(a) = after {
        out.push_str(&format!(" {a}\n"));
    }
    out
}

// ---------------------------------------------------------------------------------------------

pub struct DataLeaks;

/// Credentials a response should never carry, even on purpose.
const NEVER_SENT: &[&str] = &["password", "passwd", "cvv", "ssn", "private", "pin"];

impl Detector for DataLeaks {
    fn id(&self) -> &'static str {
        "builtin:data-leak"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[
            RuleInfo {
                id: "builtin:data-leak/no-secrets-in-logs",
                category: Category::DataLeak,
                severity: Severity::High,
                summary: "A secret (token, password, key) is written to a log.",
            },
            RuleInfo {
                id: "builtin:data-leak/no-personal-data-in-logs",
                category: Category::DataLeak,
                severity: Severity::Medium,
                summary: "Personal data (email, name, address) is written to a log.",
            },
            RuleInfo {
                id: "builtin:data-leak/no-secrets-in-errors",
                category: Category::DataLeak,
                severity: Severity::High,
                summary: "A secret or personal value is put into an error message, where it reaches logs and callers.",
            },
            RuleInfo {
                id: "builtin:data-leak/no-credentials-in-responses",
                category: Category::DataLeak,
                severity: Severity::High,
                summary: "A credential (password, card number, private key) is sent back in an HTTP response.",
            },
            RuleInfo {
                id: "builtin:data-leak/personal-data-in-responses",
                category: Category::DataLeak,
                severity: Severity::Low,
                summary: "Personal data is sent back in an HTTP response: check the caller is allowed to see it.",
            },
        ]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        for file in &cx.diff.files {
            for (f, sure) in new_facts(file, FactKind::Sink) {
                let Ok(v) = serde_json::from_str::<Value>(&f.value) else {
                    continue;
                };
                let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
                let (sink, via, name, text) = (s("sink"), s("via"), s("name"), s("text"));
                let secret = s("sensitivity") == "secret";
                let what = if secret {
                    "a credential"
                } else {
                    "personal data"
                };
                let (rule, mut severity, message) = match sink {
                    "log" => (
                        if secret {
                            "no-secrets-in-logs"
                        } else {
                            "no-personal-data-in-logs"
                        },
                        if secret {
                            Severity::High
                        } else {
                            Severity::Medium
                        },
                        format!(
                            "`{name}` ({what}) is written to a log by `{via}` in `{}`: anyone who can read the logs can {}",
                            owner(&f.key),
                            if secret { "use it" } else { "see it" }
                        ),
                    ),
                    "error" => (
                        "no-secrets-in-errors",
                        if secret {
                            Severity::High
                        } else {
                            Severity::Medium
                        },
                        format!(
                            "`{name}` ({what}) goes into an error message in `{}`: errors end up in logs, traces and responses",
                            owner(&f.key)
                        ),
                    ),
                    "response" => {
                        let w = words(name);
                        if secret && w.iter().any(|x| NEVER_SENT.contains(&x.as_str())) {
                            (
                                "no-credentials-in-responses",
                                Severity::High,
                                format!(
                                    "`{name}` is sent in a response by `{via}` in `{}`: a client should never receive it",
                                    owner(&f.key)
                                ),
                            )
                        } else if !secret {
                            (
                                "personal-data-in-responses",
                                Severity::Low,
                                format!(
                                    "personal data `{name}` is sent in a response by `{via}` in `{}`: check every client may see it",
                                    owner(&f.key)
                                ),
                            )
                        } else {
                            // Tokens and keys are sent on purpose (sign-in, key creation).
                            continue;
                        }
                    }
                    _ => continue,
                };
                if !sure {
                    severity = Severity::Low;
                }
                let at = Location::new(&file.path, f.line);
                let mut finding = Finding::new(
                    format!("builtin:data-leak/{rule}"),
                    Category::DataLeak,
                    severity,
                    at.clone(),
                    &f.key,
                    message,
                    Evidence::Flow {
                        steps: vec![at.clone()],
                    },
                )
                .with(Evidence::Code {
                    at,
                    text: text.trim().to_string(),
                });
                if sink != "response"
                    && let Some(fixed) = redact_line(text, name)
                {
                    let ctx = |k: &str| v.get(k).and_then(Value::as_str);
                    finding = finding.with_fix(line_patch(
                        &file.path,
                        f.line,
                        text,
                        &fixed,
                        ctx("before"),
                        ctx("after"),
                    ));
                }
                out.push(soften(finding, &file.path, &f.key));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------

pub struct Security;

impl Detector for Security {
    fn id(&self) -> &'static str {
        "builtin:security"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[
            RuleInfo {
                id: "builtin:security/no-secrets-in-code",
                category: Category::Security,
                severity: Severity::Critical,
                summary: "A credential is written into the code: critical for a provider key format, high for a hardcoded secret.",
            },
            RuleInfo {
                id: "builtin:security/bind-sql-parameters",
                category: Category::Security,
                severity: Severity::Medium,
                summary: "A SQL statement is built by formatting values into it instead of binding them as parameters.",
            },
            RuleInfo {
                id: "builtin:security/no-shell-interpolation",
                category: Category::Security,
                severity: Severity::High,
                summary: "A shell command is built by formatting values into it, so input can run commands.",
            },
        ]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        for file in &cx.diff.files {
            // A secret's fact changes when the literal does: a changed one is a new secret in
            // the code too (a key rotated by committing the new one).
            // Keys are `owner -> kind fingerprint`: a rotated or second secret is a new key.
            for (f, _) in new_facts(file, FactKind::Secret) {
                // After the last ` -> ` (owners can hold spaces: `<Foo as Default>::new`), less
                // the fingerprint.
                let tail = f.key.rsplit(" -> ").next().unwrap_or(&f.key);
                let kind = tail.rsplit_once(' ').map_or(tail, |(k, _)| k);
                let provider = !kind.starts_with("hardcoded");
                out.push(soften(Finding::new(
                    "builtin:security/no-secrets-in-code",
                    Category::Security,
                    if provider { Severity::Critical } else { Severity::High },
                    Location::new(&file.path, f.line),
                    &f.key,
                    if provider {
                        format!(
                            "a {kind} is written in the code: anyone with the repository can use it. Revoke it, and load it from the environment or a secret store"
                        )
                    } else {
                        format!(
                            "`{}` holds what looks like a real credential written in the code: load it from the environment or a secret store instead",
                            kind.trim_start_matches("hardcoded ")
                        )
                    },
                    // The fingerprint, never the secret.
                    Evidence::FactChange {
                        kind: f.kind,
                        key: f.key.clone(),
                        before: None,
                        after: Some(format!("fingerprint {}", f.value)),
                    },
                ), &file.path, &f.key));
            }
            for (f, sure) in new_facts(file, FactKind::DynamicSql) {
                out.push(soften(Finding::new(
                    "builtin:security/bind-sql-parameters",
                    Category::Security,
                    if sure { Severity::Medium } else { Severity::Low },
                    Location::new(&file.path, f.line),
                    &f.key,
                    format!(
                        "SQL is built by formatting values into it in `{}`: if any value comes from a user, they can rewrite the query. Bind them as parameters",
                        owner(&f.key)
                    ),
                    Evidence::Code {
                        at: Location::new(&file.path, f.line),
                        text: f.value.clone(),
                    },
                ), &file.path, &f.key));
            }
            for (f, sure) in new_facts(file, FactKind::DynamicShell) {
                out.push(soften(Finding::new(
                    "builtin:security/no-shell-interpolation",
                    Category::Security,
                    if sure { Severity::High } else { Severity::Low },
                    Location::new(&file.path, f.line),
                    &f.key,
                    format!(
                        "a shell command line is built from values in `{}`: anything in them runs as shell. Pass arguments separately, without a shell",
                        owner(&f.key)
                    ),
                    Evidence::Code {
                        at: Location::new(&file.path, f.line),
                        text: f.value.clone(),
                    },
                ), &file.path, &f.key));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------

pub struct Efficiency;

impl Detector for Efficiency {
    fn id(&self) -> &'static str {
        "builtin:efficiency"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[
            RuleInfo {
                id: "builtin:efficiency/round-trip-in-loop",
                category: Category::Efficiency,
                severity: Severity::Medium,
                summary: "A database query or network request runs once per item inside a loop (N+1).",
            },
            RuleInfo {
                id: "builtin:efficiency/allocation-in-loop",
                category: Category::Efficiency,
                severity: Severity::Info,
                summary: "A clone or copy is made on every pass of a nested loop.",
            },
            RuleInfo {
                id: "builtin:efficiency/quadratic-loop",
                category: Category::Efficiency,
                severity: Severity::Medium,
                summary: "A loop over a collection runs inside another loop over items: quadratic in their size.",
            },
        ]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        for file in &cx.diff.files {
            for (f, sure) in new_facts(file, FactKind::LoopCall) {
                let (owner, callee) = f.key.split_once(" -> ").unwrap_or((&f.key, ""));
                let at = Location::new(&file.path, f.line);
                let evidence = Evidence::Code {
                    at: at.clone(),
                    text: format!("{callee} inside a loop"),
                };
                if f.value.starts_with("round_trip") {
                    out.push(soften(Finding::new(
                        "builtin:efficiency/round-trip-in-loop",
                        Category::Efficiency,
                        if sure { Severity::Medium } else { Severity::Low },
                        at,
                        &f.key,
                        format!(
                            "`{callee}` runs inside a loop in `{owner}`: one round trip per item (an N+1). Fetch them in one query or call, or batch them"
                        ),
                        evidence,
                    ), &file.path, &f.key));
                } else {
                    let leaf = call_leaf(callee);
                    out.push(soften(Finding::new(
                        "builtin:efficiency/allocation-in-loop",
                        Category::Efficiency,
                        Severity::Info,
                        at,
                        &f.key,
                        format!(
                            "`{leaf}` allocates on every iteration of a loop in `{owner}`: borrow, or move it out of the loop, if this path is hot"
                        ),
                        evidence,
                    ), &file.path, &f.key));
                }
            }
            for (f, sure) in new_facts(file, FactKind::NestedLoop) {
                out.push(soften(Finding::new(
                    "builtin:efficiency/quadratic-loop",
                    Category::Efficiency,
                    if sure { Severity::Medium } else { Severity::Low },
                    Location::new(&file.path, f.line),
                    &f.key,
                    format!(
                        "a loop over `{}` runs inside another loop over `{}` in `{}`: that is O(n²). Index it once (a map or set) if it can grow",
                        f.value,
                        f.value,
                        owner(&f.key)
                    ),
                    Evidence::Code {
                        at: Location::new(&file.path, f.line),
                        text: format!("for … in {} inside for … in {}", f.value, f.value),
                    },
                ), &file.path, &f.key));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::{FactDiff, Severity, facts, review};

    fn findings_between(path: &str, before: &str, after: &str) -> Vec<(String, u32)> {
        let a = facts(path, before.as_bytes());
        let b = facts(path, after.as_bytes());
        review(FactDiff::new([(Some(&a), Some(&b))]))
            .findings
            .into_iter()
            .filter(|f| f.severity >= Severity::Low && !f.rule.starts_with("builtin:breaking"))
            .map(|f| (f.rule, f.at.line))
            .collect()
    }

    #[test]
    fn a_second_leak_in_the_same_function_is_found() {
        let before = "fn f(token: &str) {\n    tracing::info!(\"a {token}\");\n}\n";
        let after = "fn f(token: &str) {\n    tracing::warn!(\"b {token}\");\n    tracing::info!(\"a {token}\");\n}\n";
        assert_eq!(
            findings_between("src/a.rs", before, after),
            [("builtin:data-leak/no-secrets-in-logs".to_string(), 2)]
        );
    }

    #[test]
    fn new_formatted_sql_above_old_points_at_the_new_line() {
        let before = "fn f(db: &Db, a: u8) {\n    db.run(&format!(\"DELETE FROM a WHERE id = {}\", a));\n}\n";
        let after = "fn f(db: &Db, a: u8) {\n    db.run(&format!(\"DELETE FROM b WHERE id = {}\", a));\n    db.run(&format!(\"DELETE FROM a WHERE id = {}\", a));\n}\n";
        assert_eq!(
            findings_between("src/a.rs", before, after),
            [("builtin:security/bind-sql-parameters".to_string(), 2)]
        );
    }

    #[test]
    fn a_second_secret_in_the_same_function_is_found() {
        let key = |tail: &str| ["AK", "IA", tail].concat();
        let before = format!(
            "fn f() {{\n    let a = \"{}\";\n}}\n",
            key("IOSFODNN7EXAMPL3")
        );
        let after = format!(
            "fn f() {{\n    let b = \"{}\";\n    let a = \"{}\";\n}}\n",
            key("ZZZZZZZZ7EXAMPL4"),
            key("IOSFODNN7EXAMPL3")
        );
        assert_eq!(
            findings_between("src/a.rs", &before, &after),
            [("builtin:security/no-secrets-in-code".to_string(), 2)]
        );
    }

    #[test]
    fn secret_kind_survives_owners_with_spaces() {
        let key = ["AK", "IA", "IOSFODNN7EXAMPL3"].concat();
        let src = format!(
            "impl Default for S {{\n    fn default() -> S {{\n        let k = \"{key}\";\n        S\n    }}\n}}\n"
        );
        let f = facts("src/a.rs", src.as_bytes());
        let r = review(FactDiff::new([(None, Some(&f))]));
        let msg = &r
            .findings
            .iter()
            .find(|x| x.rule == "builtin:security/no-secrets-in-code")
            .unwrap()
            .message;
        assert!(msg.starts_with("a AWS access key is written"), "{msg}");
    }
}
