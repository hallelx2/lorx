//! The fact diff of a real Lorx commit, 6f246af ("a pending stop is never started;
//! LORX_WORKFLOW in bit run too"), from the two versions of the files it changed in
//! lorx-actions, kept under tests/fixtures. The commit changed one public signature
//! (`step_keys` gained `workflow`), added a public field to a public struct
//! (`LocalRunner::workflow`, which breaks every struct literal of it), and added one public
//! method (`Set::only_name`); the API part of the diff must be exactly that.
//!
//! The field was first missed by the person writing this test, who grepped the commit for
//! `pub fn`; the facts did not miss it.

use lorx_review::{FactDiff, FactKind, facts};

const FILES: &[(&str, &str, &str, &str)] = &[
    (
        "crates/lorx-actions/src/local.rs",
        include_str!("fixtures/6f246af/before/local.rs"),
        include_str!("fixtures/6f246af/after/local.rs"),
        "local",
    ),
    (
        "crates/lorx-actions/src/workflows.rs",
        include_str!("fixtures/6f246af/before/workflows.rs"),
        include_str!("fixtures/6f246af/after/workflows.rs"),
        "workflows",
    ),
];

fn fact_diff() -> FactDiff {
    let pairs: Vec<_> = FILES
        .iter()
        .map(|(path, before, after, _)| {
            (
                facts(path, before.as_bytes()),
                facts(path, after.as_bytes()),
            )
        })
        .collect();
    FactDiff::new(pairs.iter().map(|(b, a)| (Some(b), Some(a))))
}

#[test]
fn the_public_api_change_is_exactly_the_signature_and_the_new_method() {
    let diff = fact_diff();

    let changed: Vec<_> = diff
        .changes(FactKind::PublicApi)
        .map(|(_, c)| (c.key.as_str(), c.before.as_str(), c.after.as_str()))
        .collect();
    assert_eq!(
        changed,
        [
            (
                "lorx_actions::local::LocalRunner",
                "pub struct LocalRunner { pub root: PathBuf, pub cache: Option<Store>, pub reuse: bool, pub container: Option<String>, pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>> }",
                "pub struct LocalRunner { pub root: PathBuf, pub cache: Option<Store>, pub reuse: bool, pub container: Option<String>, pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>, pub workflow: Option<String> }",
            ),
            (
                "lorx_actions::local::step_keys",
                "pub fn step_keys(job: &Job, inst: &Instance, digest: &str) -> Vec<String>",
                "pub fn step_keys(job: &Job, inst: &Instance, digest: &str, workflow: Option<&str>) -> Vec<String>",
            ),
        ]
    );

    let added: Vec<_> = diff
        .files
        .iter()
        .flat_map(|f| f.added.iter())
        .filter(|f| f.kind == FactKind::PublicApi)
        .map(|f| (f.key.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        added,
        [(
            "lorx_actions::workflows::Set::only_name",
            "pub fn only_name(&self) -> Option<&str>"
        )]
    );

    let removed = diff
        .files
        .iter()
        .flat_map(|f| f.removed.iter())
        .filter(|f| f.kind == FactKind::PublicApi)
        .count();
    assert_eq!(removed, 0);
}

#[test]
fn nothing_else_public_moved_even_though_lines_did() {
    // Unchanged public items appear nowhere in the diff, whatever happened to their lines.
    let diff = fact_diff();
    for file in &diff.files {
        for c in &file.changed {
            if c.kind == FactKind::PublicApi {
                assert!(
                    matches!(
                        c.key.as_str(),
                        "lorx_actions::local::step_keys" | "lorx_actions::local::LocalRunner"
                    ),
                    "{c:?}"
                );
            }
        }
    }
}

#[test]
fn facts_of_each_version_are_deterministic() {
    for (path, before, after, _) in FILES {
        for src in [before, after] {
            let a = serde_json::to_string(&facts(path, src.as_bytes())).unwrap();
            let b = serde_json::to_string(&facts(path, src.as_bytes())).unwrap();
            assert_eq!(a, b, "{path}");
        }
    }
}

#[test]
fn whole_lorx_files_parse_cleanly() {
    for (path, before, after, name) in FILES {
        for src in [before, after] {
            let f = facts(path, src.as_bytes());
            assert!(!f.partial, "{name}: syntax errors in a file that compiles");
            assert!(
                f.facts.iter().any(|x| x.kind == FactKind::Complexity),
                "{name}: no functions found"
            );
        }
    }
}
