//! HAL-2269: the server's review API and `bit review` report the same review of the same two
//! commits. The pages that show a review read the API; `bit review` and the CI `review` job are
//! what people run. If these ever differ, the pages would show something the engine didn't say.

#![cfg(unix)]

use std::process::Command;

use lorx_testkit::{Git, TestServer, require_git};
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_review_api_reports_what_bit_review_reports() {
    require_git();
    let server = TestServer::start().await;
    let web = server.sign_up("anna").await;
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = web
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join("app"));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + "/anna/app.git";
    work.run(&["remote", "add", "origin", &url]);
    let write = |path: &str, text: &str| {
        let p = work.dir().join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let commit = |msg: &str| {
        work.run(&["add", "-A"]);
        work.run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@lorx.test",
            "commit",
            "-qm",
            msg,
        ]);
        work.run(&["rev-parse", "HEAD"]).trim().to_owned()
    };

    // A published crate with a public function, then a change that breaks its signature and
    // logs a token.
    write(
        "crates/core/Cargo.toml",
        "[package]\nname = \"core\"\nversion = \"0.1.0\"\n",
    );
    write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u32) -> u32 { w }\n\npub fn keep() {}\n",
    );
    write(
        "web/api.ts",
        "export function fetchRun(id: string): Promise<Run> { return get(`/runs/${id}`); }\n",
    );
    let first = commit("start");
    write(
        "crates/core/src/lib.rs",
        "pub fn plan(w: u32, limit: u32) -> u32 { w.min(limit) }\n\npub fn keep() {}\n",
    );
    write(
        "crates/core/src/lease.rs",
        "pub fn lease(job: u64, token: &str) {\n    tracing::info!(\"leased job {job} with {token}\");\n}\n",
    );
    let second = commit("lease");
    work.run(&["push", "-q", "origin", "HEAD:main"]);

    // bit review, in the clone, against the first commit (the worktree is the second).
    let out = Command::new(env!("CARGO_BIN_EXE_bit"))
        .args(["review", "--base", &first, "--json", "--no-cache"])
        .current_dir(work.dir())
        .env("BIT_NO_UPDATE_CHECK", "1")
        .env("HOME", server.scratch().join("home"))
        .env("XDG_CACHE_HOME", server.scratch().join("cache"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("LORX_BASE")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cli: Value = serde_json::from_slice(&out.stdout).unwrap();

    // The API, for the same two commits.
    let res = web
        .get(&format!(
            "/api/v1/repos/anna/app/review?base={first}&head={second}"
        ))
        .await;
    assert_eq!(res.status(), 200);
    let api: Value = res.json().await.unwrap();

    // Same review: the same findings (rules, places, messages, evidence, fixes), the same fact
    // changes, the same files. Only timings, cache use and the head's name may differ.
    assert_eq!(api["base"], json!(first));
    assert_eq!(api["head"], json!(second));
    for field in ["findings", "diff", "facts_version", "files", "versions"] {
        assert_eq!(
            api[field], cli[field],
            "{field} differs:\napi {}\ncli {}",
            api[field], cli[field]
        );
    }
    let rules: Vec<&str> = api["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap())
        .collect();
    assert!(
        rules.contains(&"builtin:data-leak/no-secrets-in-logs"),
        "{rules:?}"
    );
    assert!(rules.contains(&"builtin:breaking/public-api"), "{rules:?}");

    // With no base, the head of the default branch is reviewed against its parent.
    let res = web
        .get(&format!("/api/v1/repos/anna/app/review?head={second}"))
        .await;
    let api2: Value = res.json().await.unwrap();
    assert_eq!(api2["base"], json!(first));
    assert_eq!(api2["findings"], api["findings"]);

    // The catalog lists every rule a review reported.
    let catalog: Value = web.get("/api/v1/review/rules").await.json().await.unwrap();
    let ids: Vec<&str> = catalog
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    for r in &rules {
        assert!(ids.contains(r), "{r} not in the catalog {ids:?}");
    }
}
