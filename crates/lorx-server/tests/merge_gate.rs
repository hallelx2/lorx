//! HAL-1504: the merge gate. A branch rule can block a merge on review findings at a severity
//! (the review of the change, the engine `bit review` uses) and require every CI run on the
//! head to pass. The merge endpoint refuses with the reasons, the change request lists them,
//! and auto-merge waits on them, merging once CI passes. Runs on SQLite, and on Postgres when
//! LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

fn write(work: &Git, file: &str, text: &str) {
    let p = work.dir().join(file);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn commit(work: &Git, msg: &str) -> String {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", msg]);
    work.run(&["rev-parse", "HEAD"])
}

/// anna's repository with `files` on main and a branch rule on main from `rule`.
async fn fixture(files: &[(&str, &str)], rule: Value) -> Fixture {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "public", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{secret}@"), 1)
        + "/anna/app.git";
    Git::new(server.scratch()).run(&["clone", "-q", &url, "work"]);
    let work = Git::new(server.scratch().join("work"));
    for (f, t) in files {
        write(&work, f, t);
    }
    commit(&work, "start");
    work.run(&["push", "-q", "origin", "main"]);
    let mut rule = rule;
    rule["pattern"] = json!("main");
    let res = anna.post("/api/v1/repos/anna/app/rules", rule).await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    Fixture { server, anna, work }
}

/// Pushes `files` to `feature` and opens change request #1 from it, if not open yet.
async fn change(f: &Fixture, files: &[(&str, &str)], msg: &str) -> String {
    if f.work.run(&["branch", "--show-current"]) != "feature" {
        f.work.run(&["switch", "-qc", "feature"]);
    }
    for (p, t) in files {
        write(&f.work, p, t);
    }
    let sha = commit(&f.work, msg);
    f.work.run(&["push", "-q", "origin", "feature"]);
    let res = f.anna.get("/api/v1/repos/anna/app/crs/1").await;
    if res.status() == StatusCode::NOT_FOUND {
        let res = f
            .anna
            .post(
                "/api/v1/repos/anna/app/crs",
                json!({ "head": "feature", "title": "A change" }),
            )
            .await;
        assert_eq!(res.status(), 201);
    }
    sha
}

async fn cr(web: &WebClient) -> Value {
    web.get("/api/v1/repos/anna/app/crs/1")
        .await
        .json()
        .await
        .unwrap()
}

async fn until(web: &WebClient, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..300 {
        let c = cr(web).await;
        if done(&c) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never {what}: {}", cr(web).await);
}

async fn merge(web: &WebClient) -> (StatusCode, Value) {
    let res = web
        .post(
            "/api/v1/repos/anna/app/crs/1/merge",
            json!({ "method": "merge" }),
        )
        .await;
    let s = res.status();
    (s, res.json().await.unwrap_or(Value::Null))
}

fn blockers(c: &Value) -> Vec<Value> {
    c["merge_blockers"].as_array().cloned().unwrap_or_default()
}

const CLEAN: &str =
    "pub fn lease(job: &Job) {\n    tracing::info!(\"leased job {}\", job.id);\n}\n";
const LEAKS: &str = "pub fn lease(job: &Job, token: &str) {\n    tracing::info!(\"leased job {} with token {token}\", job.id);\n}\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_findings_at_the_rules_level_block_the_merge_until_a_push_fixes_them() {
    let f = fixture(
        &[("src/lease.rs", CLEAN)],
        json!({ "review_block_at": "high" }),
    )
    .await;
    let rules: Value = f
        .anna
        .get("/api/v1/repos/anna/app/rules")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(rules["items"][0]["review_block_at"], "high", "{rules}");
    assert_eq!(rules["items"][0]["require_checks"], false, "{rules}");

    // A token written to a log: a high data-leak finding.
    let head = change(&f, &[("src/lease.rs", LEAKS)], "log the token").await;
    let c = until(&f.anna, "checked", |c| {
        c["mergeable"]["state"] == "clean" && c["head"]["sha"] == head.as_str()
    })
    .await;
    let b = blockers(&c);
    assert_eq!(b.len(), 1, "{c}");
    assert_eq!(b[0]["kind"], "review");
    assert_eq!(b[0]["pending"], false);
    // The leak, and the breaking change the new `token` parameter makes: both high.
    let details: Vec<&str> = b[0]["details"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap())
        .collect();
    assert!(
        details
            .iter()
            .any(|d| d.starts_with("high builtin:data-leak/no-secrets-in-logs at src/lease.rs:2")),
        "{details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| d.starts_with("high builtin:breaking/public-api at src/lease.rs:1")),
        "{details:?}"
    );

    let (s, body) = merge(&f.anna).await;
    assert_eq!(s, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "checks", "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("src/lease.rs:2"),
        "{body}"
    );

    // The fix: the gate opens, and it merges.
    let head = change(&f, &[("src/lease.rs", CLEAN)], "stop logging the token").await;
    let c = until(&f.anna, "rechecked", |c| {
        c["mergeable"]["state"] == "clean" && c["head"]["sha"] == head.as_str()
    })
    .await;
    assert!(blockers(&c).is_empty(), "{c}");
    let (s, body) = merge(&f.anna).await;
    assert_eq!(s, StatusCode::OK, "{body}");

    // Off: nothing blocks.
    let id = rules["items"][0]["id"].as_str().unwrap();
    let res = f
        .anna
        .send(
            Method::PATCH,
            &format!("/api/v1/repos/anna/app/rules/{id}"),
            Some(json!({ "review_block_at": "off" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let r: Value = res.json().await.unwrap();
    assert!(r["review_block_at"].is_null(), "{r}");
    let res = f
        .anna
        .send(
            Method::PATCH,
            &format!("/api/v1/repos/anna/app/rules/{id}"),
            Some(json!({ "review_block_at": "severe" })),
        )
        .await;
    assert_eq!(res.status(), 422);
    let _ = &f.server;
}

/// A runner's side of the API: plain HTTP with its credential.
struct RunnerClient {
    http: reqwest::Client,
    base: String,
    credential: String,
}

impl RunnerClient {
    async fn new(server: &TestServer, web: &WebClient) -> RunnerClient {
        let res = web
            .post("/api/v1/user/runners/registration-token", json!({}))
            .await;
        assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
        let token = res.json::<Value>().await.unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let res = reqwest::Client::new()
            .post(format!("{}/api/v1/runner/register", server.base_url()))
            .json(&json!({ "token": token, "name": "r", "labels": [], "os": "linux", "arch": "x64", "version": "t" }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let body: Value = res.json().await.unwrap();
        RunnerClient {
            http: reqwest::Client::new(),
            base: server.base_url(),
            credential: body["credential"].as_str().unwrap().to_owned(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let res = self
            .http
            .post(format!("{}/api/v1{path}", self.base))
            .bearer_auth(&self.credential)
            .json(&body)
            .send()
            .await
            .unwrap();
        let s = res.status();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    /// Leases every job waiting and finishes it with `outcome`; how many there were.
    async fn finish_all(&self, outcome: &str) -> usize {
        let mut n = 0;
        loop {
            let (s, job) = self
                .post("/runner/lease", json!({ "labels": [], "os": "linux", "arch": "x64", "version": "t", "wait_secs": 2 }))
                .await;
            if s == StatusCode::NO_CONTENT {
                return n;
            }
            assert_eq!(s, StatusCode::OK, "{job}");
            let id = job["id"].as_str().unwrap();
            let (s, body) = self
                .post(
                    &format!("/runner/jobs/{id}/finish"),
                    json!({ "outcome": outcome, "result": {} }),
                )
                .await;
            assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
            n += 1;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn required_checks_block_until_ci_passes_and_auto_merge_waits_then_merges() {
    let f = fixture(
        &[(".lorx/actions/ci.yml", "build: echo hi\n")],
        json!({ "require_checks": true }),
    )
    .await;
    let runner = RunnerClient::new(&f.server, &f.anna).await;
    // main's own run, out of the way.
    assert!(runner.finish_all("passed").await >= 1);

    let head = change(&f, &[("b.txt", "b\n")], "add b").await;
    let c = until(&f.anna, "waiting for CI", |c| {
        c["mergeable"]["state"] == "clean"
            && c["head"]["sha"] == head.as_str()
            && blockers(c).iter().any(|b| b["kind"] == "checks")
    })
    .await;
    let b = blockers(&c);
    assert_eq!(b[0]["pending"], true, "{c}");
    let (s, body) = merge(&f.anna).await;
    assert_eq!(s, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "checks", "{body}");

    // Armed, it waits: it says so once, and stays armed.
    let res = f
        .anna
        .send(
            Method::PUT,
            "/api/v1/repos/anna/app/crs/1/auto-merge",
            Some(json!({ "method": "merge" })),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let c = until(&f.anna, "noted waiting", |c| {
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "auto_merge_waiting")
    })
    .await;
    assert!(!c["auto_merge"].is_null(), "{c}");
    assert_eq!(c["state"], "open");

    // CI fails: still blocked, now not pending, and still armed.
    assert_eq!(runner.finish_all("failed").await, 1);
    let c = until(&f.anna, "failed CI", |c| {
        blockers(c)
            .iter()
            .any(|b| b["kind"] == "checks" && b["pending"] == false)
    })
    .await;
    assert!(
        blockers(&c)[0]["message"]
            .as_str()
            .unwrap()
            .contains("didn't pass"),
        "{c}"
    );
    assert!(!c["auto_merge"].is_null(), "{c}");

    // Re-run, and pass: it merges by itself, as the run finishes.
    let runs: Value = f
        .anna
        .get("/api/v1/repos/anna/app/runs?branch=feature")
        .await
        .json()
        .await
        .unwrap();
    let number = runs["items"][0]["number"].as_i64().unwrap();
    let res = f
        .anna
        .post(
            &format!("/api/v1/repos/anna/app/runs/{number}/rerun"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    // The re-run's job, and (once it passes and auto-merge fires) main's run for the merge.
    assert!(runner.finish_all("passed").await >= 1);
    let c = until(&f.anna, "auto-merged", |c| c["state"] == "merged").await;
    assert_eq!(c["merged_by"], "anna", "{c}");
}
