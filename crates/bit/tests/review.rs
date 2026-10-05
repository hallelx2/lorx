//! HAL-1717: `bit review` on real checkouts: the working tree, staged changes and a commit,
//! untracked and deleted files, the fact cache, JSON output, and exit codes.

#![cfg(unix)]

use std::{path::Path, process::Command};

use serde_json::Value;

struct Repo {
    dir: tempfile::TempDir,
    cache: tempfile::TempDir,
}

impl Repo {
    fn new() -> Repo {
        let r = Repo {
            dir: tempfile::tempdir().unwrap(),
            cache: tempfile::tempdir().unwrap(),
        };
        r.git(&["init", "-qb", "main"]);
        r.write(
            "crates/core/src/lib.rs",
            "pub fn plan(w: u32) -> u32 { w }\n\npub fn keep() {}\n\nfn helper() {}\n",
        );
        r.write(
            "web/api.ts",
            "export function fetchRun(id: string): Promise<Run> { return get(`/runs/${id}`); }\n",
        );
        r.write("README.md", "# hi\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, file: &str, text: &str) {
        let p = self.path().join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(self.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn bit(&self, args: &[&str]) -> (i32, String, String) {
        self.bit_env(args, &[])
    }

    fn bit_env(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_bit"))
            .args(args)
            // A runner's variables never leak in from the shell running the tests.
            .env_remove("LORX_BASE")
            .env_remove("LORX_HEAD")
            .envs(env.iter().copied())
            .current_dir(self.path())
            .env("XDG_CACHE_HOME", self.cache.path())
            .env("HOME", self.cache.path())
            .env("BIT_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn json(&self, args: &[&str]) -> Value {
        let mut all = vec!["review", "--json"];
        all.extend_from_slice(args);
        let (code, out, err) = self.bit(&all);
        assert_eq!(code, 0, "{out}\n{err}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}\n{err}"))
    }
}

/// (kind, key) of every changed fact in a review.
fn changed(r: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in r["diff"]["files"].as_array().unwrap() {
        for c in f["changed"].as_array().unwrap() {
            out.push((
                c["kind"].as_str().unwrap().to_owned(),
                c["key"].as_str().unwrap().to_owned(),
            ));
        }
    }
    out
}

fn added(r: &Value, kind: &str) -> Vec<String> {
    let mut out = Vec::new();
    for f in r["diff"]["files"].as_array().unwrap() {
        for a in f["added"].as_array().unwrap() {
            if a["kind"] == kind {
                out.push(a["key"].as_str().unwrap().to_owned());
            }
        }
    }
    out
}

#[test]
fn reviews_the_working_tree_against_head() {
    let r = Repo::new();
    r.write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u32, strict: bool) -> u32 { w }\n\npub fn keep() {}\n\nfn helper() {}\n",
    );
    r.write("crates/core/src/new.rs", "pub fn fresh() {}\n");
    r.write("README.md", "# changed, but no pack reads it\n");
    let v = r.json(&[]);
    assert_eq!(v["head"], "working tree");
    // The README is not read; the untracked new.rs is.
    assert_eq!(v["files"], 2);
    assert!(changed(&v).contains(&("public_api".into(), "core::plan".into())));
    assert_eq!(added(&v, "public_api"), ["core::new::fresh"]);
    // The new parameter breaks callers; the new function breaks nothing.
    let findings = v["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["rule"], "builtin:breaking/public-api");
    assert_eq!(findings[0]["severity"], "high");
    assert_eq!(findings[0]["at"]["path"], "crates/core/src/lib.rs");
    assert_eq!(findings[0]["evidence"][0]["type"], "fact_change");
}

/// HAL-1503's acceptance: a logged token is a high `no-secrets-in-logs` finding, with a fix
/// that applies and leaves the token out of the log.
#[test]
fn a_logged_token_comes_with_a_fix_that_applies() {
    let r = Repo::new();
    r.write(
        "crates/core/src/lease.rs",
        "pub fn lease(job: u64, token: &str) {\n    tracing::info!(\"leased job {job} with {token}\");\n}\n",
    );
    let v = r.json(&[]);
    let f = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["rule"] == "builtin:data-leak/no-secrets-in-logs")
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(f["severity"], "high");
    assert_eq!(f["at"]["path"], "crates/core/src/lease.rs");
    assert_eq!(f["at"]["line"], 2);
    let patch = f["fix"]["diff"].as_str().unwrap();
    std::fs::write(r.path().join("fix.patch"), patch).unwrap();
    r.git(&["apply", "fix.patch"]);
    let fixed = std::fs::read_to_string(r.path().join("crates/core/src/lease.rs")).unwrap();
    assert!(
        fixed.contains("tracing::info!(\"leased job {job} with [redacted]\");"),
        "{fixed}"
    );
    // And the review is clean afterwards.
    std::fs::remove_file(r.path().join("fix.patch")).unwrap();
    let after = r.json(&[]);
    assert!(
        !after["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["category"] == "data_leak"),
        "{after}"
    );
}

#[test]
fn a_package_marked_unpublished_makes_api_changes_info() {
    let r = Repo::new();
    r.write(
        "crates/core/Cargo.toml",
        "[package]\nname = \"core\"\npublish = false\n",
    );
    r.write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u32, strict: bool) -> u32 { w }\n\npub fn keep() {}\n\nfn helper() {}\n",
    );
    let v = r.json(&[]);
    let f = &v["findings"][0];
    assert_eq!(f["severity"], "info", "{f}");
    assert!(
        f["message"].as_str().unwrap().contains("core is internal"),
        "{f}"
    );
    // So a gate at low passes.
    assert_eq!(r.bit(&["review", "--fail-on", "low"]).0, 0);
}

#[test]
fn staged_only_and_a_commit() {
    let r = Repo::new();
    r.write(
        "web/api.ts",
        "export function fetchRun(id: string, full: boolean): Promise<Run> { return get(`/runs/${id}`); }\n",
    );
    r.git(&["add", "web/api.ts"]);
    // Unstaged on top: --staged must not see it.
    r.write(
        "crates/core/src/lib.rs",
        "pub fn plan() -> u32 { 1 }\n\npub fn keep() {}\n\nfn helper() {}\n",
    );
    let staged = r.json(&["--staged"]);
    // Fact kinds in their order: the signature, then its public face.
    assert_eq!(
        changed(&staged),
        [
            ("symbol".into(), "fetchRun".into()),
            ("public_api".into(), "fetchRun".into())
        ]
    );

    r.git(&["commit", "-qm", "full runs"]);
    let commit = r.json(&["--commit", "HEAD"]);
    assert_eq!(commit["files"], 1);
    assert!(changed(&commit).contains(&("public_api".into(), "fetchRun".into())));
}

#[test]
fn deleted_files_and_the_first_commit() {
    let r = Repo::new();
    std::fs::remove_file(r.path().join("web/api.ts")).unwrap();
    let v = r.json(&[]);
    let file = &v["diff"]["files"][0];
    assert_eq!(file["status"], "deleted");
    assert!(
        file["removed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "public_api" && f["key"] == "fetchRun")
    );

    // The root commit has no parent: everything in it is new.
    let first = r.json(&["--commit", "HEAD"]);
    assert_eq!(first["base"], Value::Null);
    assert_eq!(first["files"], 2);
    let (_, out, _) = r.bit(&["review", "--commit", "HEAD"]);
    assert!(out.contains("against nothing (root commit)"), "{out}");
}

#[test]
fn an_unreadable_file_is_an_error_not_a_deletion() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new();
    let file = r.path().join("web/api.ts");
    // Changed and then made unreadable, so git has to list it.
    r.write("web/api.ts", "export function fetchRun(): void {}\n");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads anything, so the case only exists for other users.
    if std::fs::read(&file).is_ok() {
        return;
    }
    r.write("crates/core/src/lib.rs", "pub fn plan() {}\n");
    let (code, out, err) = r.bit(&["review"]);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!out.contains("(deleted)"), "{out}");
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("reading web/api.ts"), "{err}");
}

#[test]
fn facts_come_from_the_cache_the_second_time() {
    let r = Repo::new();
    r.write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u64) -> u64 { w }\n",
    );
    let first = r.json(&[]);
    assert_eq!(first["from_cache"], 0);
    let second = r.json(&[]);
    assert_eq!(second["files"], 1);
    assert_eq!(second["versions"], 2);
    assert_eq!(second["from_cache"], 2, "both versions of lib.rs");
    assert_eq!(first["diff"], second["diff"]);
    let fresh = r.json(&["--no-cache"]);
    assert_eq!(fresh["from_cache"], 0);
}

#[test]
fn human_output_shows_what_other_code_can_see() {
    let r = Repo::new();
    r.write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u32, strict: bool) -> u32 { if strict { w } else { 0 } }\n\npub fn keep() {}\n\nfn helper() {}\n",
    );
    let (code, out, err) = r.bit(&["review"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("Reviewed working tree against"), "{out}");
    assert!(out.contains("1 finding\n"), "{out}");
    assert!(
        out.contains("HIGH breaking crates/core/src/lib.rs:1 [builtin:breaking/public-api]"),
        "{out}"
    );
    assert!(
        out.contains(
            "`core::plan` now takes `strict: bool`: every caller outside this crate must change"
        ),
        "{out}"
    );
    assert!(out.contains("~ public api core::plan"), "{out}");
    assert!(out.contains("- pub fn plan(w: u32) -> u32"), "{out}");
    assert!(
        out.contains("+ pub fn plan(w: u32, strict: bool) -> u32"),
        "{out}"
    );
    // Complexity changed too, but that is internal: counted, not listed, unless --all.
    assert!(out.contains("internal change"), "{out}");
    let (_, all, _) = r.bit(&["review", "--all"]);
    assert!(all.contains("complexity core::plan"), "{all}");
    // A high finding fails a gate at high, not at critical.
    assert_eq!(r.bit(&["review", "--fail-on", "high"]).0, 1);
    assert_eq!(r.bit(&["review", "--fail-on", "critical"]).0, 0);
}

#[test]
fn bad_arguments_say_so() {
    let r = Repo::new();
    let (code, _, err) = r.bit(&["review", "--fail-on", "severe"]);
    assert_ne!(code, 0);
    assert!(err.contains("--fail-on takes"), "{err}");
    let (code, _, err) = r.bit(&["review", "--commit", "nope"]);
    assert_ne!(code, 0);
    assert!(err.contains("no commit nope"), "{err}");
    // Nothing changed, so nothing to fail on.
    let (code, _, _) = r.bit(&["review", "--fail-on", "info"]);
    assert_eq!(code, 0);
}

/// HAL-2212: in a CI job, `--ci` reviews the job's commit (LORX_HEAD) against the run's base
/// (LORX_BASE), whatever is in the working tree, and passes with a note when there is no base.
#[test]
fn in_ci_it_reviews_the_jobs_commit_against_the_runs_base() {
    let r = Repo::new();
    let rev = |r: &Repo| {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(r.path())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let base = rev(&r);

    // No base: nothing to compare, and the job passes; as JSON, a reason.
    let (code, out, err) = r.bit(&["review", "--ci", "--fail-on", "high"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("nothing to review"), "{out}");
    let (code, out, _) = r.bit(&["review", "--ci", "--json"]);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(v["skipped"].as_str().unwrap().contains("LORX_BASE"), "{v}");

    // A commit that logs a token, reviewed against the base: the job fails on it.
    r.write(
        "crates/core/src/lease.rs",
        "pub fn lease(job: u64, token: &str) {\n    tracing::info!(\"leased job {job} with {token}\");\n}\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "lease"]);
    let head = rev(&r);
    // What is in the working tree afterwards is not the job's commit, and isn't reviewed.
    r.write(
        "crates/core/src/other.rs",
        "pub fn other(password: &str) { println!(\"{password}\"); }\n",
    );
    let env = [("LORX_BASE", base.as_str()), ("LORX_HEAD", head.as_str())];
    let (code, out, err) = r.bit_env(&["review", "--ci", "--json", "--fail-on", "high"], &env);
    assert_eq!(code, 1, "{out}\n{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let rules: Vec<(&str, &str)> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["rule"].as_str().unwrap(),
                f["at"]["path"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(
        rules.contains(&(
            "builtin:data-leak/no-secrets-in-logs",
            "crates/core/src/lease.rs"
        )),
        "{v}"
    );
    assert!(
        !rules.iter().any(|(_, p)| *p == "crates/core/src/other.rs"),
        "{v}"
    );

    // A base this checkout doesn't have is an error, not a silent pass.
    let (code, _, err) = r.bit_env(
        &["review", "--ci"],
        &[("LORX_BASE", "0123456789abcdef0123456789abcdef01234567")],
    );
    assert_ne!(code, 0);
    assert!(err.contains("no commit"), "{err}");
}
