//! GitHub App CI bridge: link a repository, receive signed webhooks, fetch the commit, start
//! CI, and report Check Runs. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_testkit::{
    APP_ID, INSTALLATION_ID, MockGitHubApp, TestServer, WEBHOOK_SECRET, require_git,
};
use serde_json::{Value, json};

const CI: &str = "\
lint: echo lint
";

struct Fixture {
    server: TestServer,
    anna: lorx_testkit::WebClient,
    app: MockGitHubApp,
    pem: String,
}

async fn fixture() -> Fixture {
    require_git();
    let app = MockGitHubApp::start().await;
    let pem = rsa_pem();
    let api = app.api_base();
    let git = app.git_base();
    let key = pem.clone();
    let server = TestServer::builder()
        .configure(move |c| {
            c.github_app = Some(lorx_server::config::GitHubAppConfig {
                app_id: APP_ID.into(),
                private_key: Some(key),
                private_key_file: None,
                webhook_secret: WEBHOOK_SECRET.into(),
                api_base: api,
                git_base: git,
                fast_retry: true,
            });
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture {
        server,
        anna,
        app,
        pem,
    }
}

fn rsa_pem() -> String {
    let out = std::process::Command::new("openssl")
        .args(["genrsa", "2048"])
        .output()
        .expect("openssl genrsa");
    assert!(out.status.success(), "openssl genrsa failed");
    String::from_utf8(out.stdout).unwrap()
}

async fn link_github_account(f: &Fixture, username: &str, login: &str) {
    let user = f
        .server
        .state
        .store
        .user_by_username(username)
        .await
        .unwrap()
        .unwrap();
    f.server
        .state
        .store
        .link_identity(
            &user.id,
            "github",
            &lorx_db::ProviderProfile {
                provider_user_id: lorx_testkit::github_user_id(login).to_string(),
                login: login.to_owned(),
                name: login.to_owned(),
                verified_email: None,
            },
        )
        .await
        .unwrap();
}

async fn link(f: &Fixture) {
    let user = f
        .server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let linked = f
        .server
        .state
        .store
        .identities_of(&user.id)
        .await
        .unwrap()
        .iter()
        .any(|identity| identity.provider == "github");
    if !linked {
        link_github_account(f, "anna", "anna").await;
    }
    f.app.put_repo("acme", "app", &[("README.md", "link\n")]);
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await;
    assert_eq!(
        res.status(),
        200,
        "link: {}",
        res.text().await.unwrap_or_default()
    );
}

async fn post_webhook(
    server: &TestServer,
    event: &str,
    delivery: &str,
    body: &Value,
    secret: &str,
) -> reqwest::Response {
    let bytes = serde_json::to_vec(body).unwrap();
    let sig = lorx_server::github_app::sign_body(secret, &bytes);
    reqwest::Client::new()
        .post(server.url("/api/v1/github/app/webhook"))
        .header("content-type", "application/json")
        .header("x-github-event", event)
        .header("x-github-delivery", delivery)
        .header("x-hub-signature-256", sig)
        .body(bytes)
        .send()
        .await
        .unwrap()
}

async fn wait_runs(f: &Fixture) -> Value {
    for _ in 0..80 {
        let res = f.anna.get("/api/v1/repos/anna/app/runs").await;
        if res.status() == 200 {
            let v: Value = res.json().await.unwrap();
            if v["items"].as_array().is_some_and(|a| !a.is_empty()) {
                return v;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no GitHub-triggered run appeared");
}

async fn wait_checks(app: &MockGitHubApp) -> Vec<lorx_testkit::RecordedCheck> {
    for _ in 0..80 {
        let checks = app.checks();
        if !checks.is_empty() {
            return checks;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no GitHub Check Run was created");
}

fn push_payload(sha: &str) -> Value {
    push_payload_on("main", sha)
}

fn push_payload_on(branch: &str, sha: &str) -> Value {
    json!({
        "ref": format!("refs/heads/{branch}"),
        "before": "0000000000000000000000000000000000000000",
        "after": sha,
        "deleted": false,
        "repository": {
            "name": "app",
            "full_name": "acme/app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    })
}

async fn list_runs(f: &Fixture) -> Vec<Value> {
    f.anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

async fn wait_run_count(f: &Fixture, n: usize) -> Vec<Value> {
    for _ in 0..80 {
        let items = list_runs(f).await;
        if items.len() >= n {
            return items;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("wanted {n} runs, got {:?}", list_runs(f).await);
}

async fn wait_run_status(f: &Fixture, commit: &str, status: &str) -> Value {
    for _ in 0..80 {
        if let Some(run) = list_runs(f)
            .await
            .into_iter()
            .find(|r| r["commit"] == commit && r["status"] == status)
        {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "no run for {commit} with status {status}: {:?}",
        list_runs(f).await
    );
}

#[tokio::test]
async fn unconfigured_github_app_leaves_the_server_and_link_api_alone() {
    let server = TestServer::start().await;
    let health = server
        .http()
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private" }),
    )
    .await;
    let res = anna.get("/api/v1/repos/anna/app/github").await;
    assert_eq!(res.status(), 404);
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/github/app/webhook"))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn linking_inspecting_and_unlinking_a_github_repo() {
    let f = fixture().await;
    let res = f.anna.get("/api/v1/repos/anna/app/github").await;
    assert_eq!(res.status(), 404);

    f.app.put_repo("acme", "app", &[("README.md", "link\n")]);
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await;
    assert_eq!(res.status(), 422, "linking needs a GitHub account");

    link_github_account(&f, "anna", "anna").await;
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "missing",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await;
    assert_eq!(res.status(), 422);

    f.app.set_permission("anna", "write");
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await;
    assert_eq!(res.status(), 422, "write permission is not enough to link");
    f.app.set_permission("anna", "admin");

    f.app.put_repo("acme", "app", &[("README.md", "link\n")]);
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID + 1,
            })),
        )
        .await;
    assert_eq!(res.status(), 422);

    link(&f).await;
    let res = f.anna.get("/api/v1/repos/anna/app/github").await;
    assert_eq!(res.status(), 200);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["full_name"], "acme/app");
    assert_eq!(body["installation_id"], INSTALLATION_ID);
    assert_eq!(body["enabled"], true);

    let bob = f.server.sign_up("bob").await;
    let res = bob.get("/api/v1/repos/anna/app/github").await;
    assert_eq!(res.status(), 404);

    let res = f
        .anna
        .send(
            reqwest::Method::DELETE,
            "/api/v1/repos/anna/app/github",
            None,
        )
        .await;
    assert_eq!(res.status(), 204);
    let res = f.anna.get("/api/v1/repos/anna/app/github").await;
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn webhook_rejects_a_bad_signature_and_deduplicates_deliveries() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "hi\n")],
    );
    let body = push_payload(&sha);

    let res = post_webhook(&f.server, "push", "del-1", &body, "wrong-secret").await;
    assert_eq!(res.status(), 401);

    let res = post_webhook(&f.server, "push", "del-1", &body, WEBHOOK_SECRET).await;
    assert_eq!(
        res.status(),
        202,
        "{}",
        res.text().await.unwrap_or_default()
    );

    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"].as_array().unwrap().len(), 1);
    assert_eq!(runs["items"][0]["trigger"], "github");
    assert_eq!(runs["items"][0]["commit"], sha);

    let mut again = Value::Null;
    for _ in 0..40 {
        let res = post_webhook(&f.server, "push", "del-1", &body, WEBHOOK_SECRET).await;
        if res.status() == 200 {
            again = res.json().await.unwrap();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(again["status"], "duplicate");

    tokio::time::sleep(Duration::from_millis(300)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_push_starts_ci_and_creates_a_check_run() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "hi\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);

    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["workflow"], "ci");
    let checks = wait_checks(&f.app).await;
    assert_eq!(checks[0].name, "Lorx / ci");
    assert_eq!(checks[0].head_sha, sha);
    assert!(
        checks[0]
            .details_url
            .as_deref()
            .is_some_and(|u| u.contains("/anna/app/actions/runs/")),
        "{:?}",
        checks[0].details_url
    );
    assert!(f.app.last_jwt().is_some_and(|j| j.split('.').count() == 3));

    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let dir = f.server.state.data.repo(&repo.id);
    let trusted = lorx_server::git::rev_parse(&dir, "refs/github/heads/main")
        .await
        .unwrap();
    assert_eq!(trusted, sha);
    assert!(
        lorx_server::git::on_branch_or_tag(&dir, &sha)
            .await
            .unwrap()
    );

    finish_queued_job(&f).await;
    let check_id = checks[0].id;
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.id == check_id)
            && check.status == "completed"
            && check.conclusion.as_deref() == Some("success")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "Check Run {check_id} did not complete: {:?}",
        f.app.checks()
    );
}

async fn finish_queued_job(f: &Fixture) {
    finish_queued_job_with(
        f,
        json!({
            "outcome": "passed",
            "result": { "steps": [{ "name": "lint", "outcome": "passed", "seconds": 0.1 }] }
        }),
    )
    .await;
}

async fn finish_queued_job_with(f: &Fixture, report: Value) {
    let res = f
        .anna
        .post("/api/v1/user/runners/registration-token", json!({}))
        .await;
    assert_eq!(
        res.status(),
        201,
        "registration token: {}",
        res.text().await.unwrap_or_default()
    );
    let token = res.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let registered: Value = reqwest::Client::new()
        .post(f.server.url("/api/v1/runner/register"))
        .json(&json!({
            "token": token,
            "name": "github-ci",
            "labels": ["fast"],
            "os": "linux",
            "arch": "x64",
            "version": "t"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let credential = registered["credential"].as_str().unwrap();
    let http = reqwest::Client::new();
    let mut job = None;
    for _ in 0..40 {
        let res = http
            .post(f.server.url("/api/v1/runner/lease"))
            .bearer_auth(credential)
            .json(&json!({
                "labels": [],
                "os": "linux",
                "arch": "x64",
                "version": "t",
                "wait_secs": 1
            }))
            .send()
            .await
            .unwrap();
        if res.status() == 200 {
            job = Some(res.json::<Value>().await.unwrap());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let job = job.expect("a GitHub-triggered job to lease");
    let id = job["id"].as_str().unwrap();
    let res = http
        .post(f.server.url(&format!("/api/v1/runner/jobs/{id}/finish")))
        .bearer_auth(credential)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        204,
        "finish: {}",
        res.text().await.unwrap_or_default()
    );
    let _ = &f.pem;
}

/// The check, once it has finished as a failure.
async fn failed_check(f: &Fixture) -> lorx_testkit::RecordedCheck {
    for _ in 0..80 {
        let done = f
            .app
            .checks()
            .into_iter()
            .find(|c| c.status == "completed" && c.conclusion.as_deref() == Some("failure"));
        if let Some(check) = done {
            return check;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no failed Check Run: {:?}", f.app.checks());
}

#[tokio::test]
async fn a_failed_run_says_on_github_which_step_failed() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    let body = push_payload(&sha);
    let res = post_webhook(&f.server, "push", "del-fails", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "run", "outcome": "failed", "seconds": 0.1, "code": 3 }] }
        }),
    )
    .await;
    let summary = failed_check(&f).await.summary.unwrap_or_default();
    assert!(
        summary.contains("Job `lint` failed at step `run` (exit code 3)."),
        "{summary}"
    );
}

#[tokio::test]
async fn an_invalid_workflow_says_on_github_what_is_wrong_and_where() {
    let f = fixture().await;
    link(&f).await;
    let broken = "lint: echo lint\ntest:\n  needs: [nobody]\n  run: echo test\n";
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", broken)]);
    let body = push_payload(&sha);
    let res = post_webhook(&f.server, "push", "del-broken", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    let summary = failed_check(&f).await.summary.unwrap_or_default();
    assert!(
        summary.contains("`.lorx/actions/ci.yml` line 3: ") && summary.contains("nobody"),
        "{summary}"
    );
}

#[tokio::test]
async fn a_pull_request_synchronize_starts_ci_for_the_head_commit() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr\n")],
    );
    let body = json!({
        "action": "synchronize",
        "number": 1,
        "pull_request": {
            "number": 1,
            "head": {
                "sha": sha,
                "ref": "feature",
                "repo": { "full_name": "acme/app" }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(&f.server, "pull_request", "del-pr", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["commit"], sha);
    assert_eq!(runs["items"][0]["branch"], "feature");
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let dir = f.server.state.data.repo(&repo.id);
    assert!(
        lorx_server::git::on_branch_or_tag(&dir, &sha)
            .await
            .unwrap(),
        "same-repository pull request heads are trusted"
    );
}

#[tokio::test]
async fn a_fork_pull_request_does_not_trust_the_head_for_secrets() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "fork\n")],
    );
    let body = json!({
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "head": {
                "sha": sha,
                "ref": "feature",
                "repo": { "full_name": "contributor/app" }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(&f.server, "pull_request", "del-fork", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["commit"], sha);
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let dir = f.server.state.data.repo(&repo.id);
    assert!(
        !lorx_server::git::on_branch_or_tag(&dir, &sha)
            .await
            .unwrap(),
        "fork pull request heads stay untrusted"
    );
}

#[tokio::test]
async fn a_disabled_link_ignores_pushes() {
    let f = fixture().await;
    link_github_account(&f, "anna", "anna").await;
    f.app.put_repo("acme", "app", &[("README.md", "off\n")]);
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
                "enabled": false
            })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "hi\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-off",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(runs["items"].as_array().unwrap().is_empty(), "{runs}");
}

#[tokio::test]
async fn an_exhausted_delivery_is_requeued_when_github_redelivers_it() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "retry\n")],
    );
    f.app.hide_repo("acme", "app");
    let body = push_payload(&sha);
    let res = post_webhook(&f.server, "push", "del-retry", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);

    let mut exhausted = false;
    for _ in 0..150 {
        if let Some(delivery) = f
            .server
            .state
            .store
            .github_delivery("del-retry")
            .await
            .unwrap()
            && delivery.status == "exhausted"
        {
            exhausted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(exhausted, "the delivery never reached exhausted");
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(runs["items"].as_array().unwrap().is_empty(), "{runs}");

    f.app.restore_repo("acme", "app");
    let res = post_webhook(&f.server, "push", "del-retry", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    let again: Value = res.json().await.unwrap();
    assert_eq!(again["status"], "accepted");
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["commit"], sha);
}

/// Reproduction for #156: a push Lorx gives up on currently tells nobody.
#[tokio::test]
async fn a_push_lorx_gives_up_on_posts_a_failed_check() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "lost\n")],
    );
    f.app.hide_repo("acme", "app");
    let res = post_webhook(
        &f.server,
        "push",
        "del-lost",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    let mut exhausted = false;
    for _ in 0..200 {
        if let Some(delivery) = f
            .server
            .state
            .store
            .github_delivery("del-lost")
            .await
            .unwrap()
            && delivery.status == "exhausted"
        {
            exhausted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let last = f
        .server
        .state
        .store
        .github_delivery("del-lost")
        .await
        .unwrap();
    assert!(exhausted, "the delivery never reached exhausted: {last:?}");
    for _ in 0..80 {
        if f.app.checks().iter().any(|c| {
            c.head_sha == sha
                && c.conclusion.as_deref() == Some("failure")
                && c.summary
                    .as_deref()
                    .is_some_and(|s| s.contains("could not start"))
        }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "no failed check said Lorx could not start: {:?}",
        f.app.checks()
    );
}

#[tokio::test]
async fn a_lost_push_shows_on_github_settings_and_can_be_retried() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "retry-ui\n")],
    );
    f.app.hide_repo("acme", "app");
    post_webhook(
        &f.server,
        "push",
        "del-settings",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    let mut exhausted = false;
    for _ in 0..200 {
        if f.server
            .state
            .store
            .github_delivery("del-settings")
            .await
            .unwrap()
            .is_some_and(|d| d.status == "exhausted")
        {
            exhausted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(exhausted);
    let listed = f
        .anna
        .get("/api/v1/repos/anna/app/github/deliveries")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(listed[0]["id"], "del-settings");
    let reason = listed[0]["error"].as_str().unwrap_or("");
    assert!(!reason.is_empty(), "{listed}");
    assert!(!reason.contains("ghs_"), "{reason}");
    f.app.restore_repo("acme", "app");
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/github/deliveries/del-settings/retry",
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 204);
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["commit"], sha);
    let mut cleared = false;
    for _ in 0..80 {
        let checks = f.app.checks();
        if checks.iter().any(|c| {
            c.head_sha == sha
                && c.summary.as_deref().is_some_and(|s| {
                    s.contains("Lorx could not start") || s.contains("A retry started")
                })
                && c.conclusion.as_deref() == Some("success")
        }) {
            cleared = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        cleared,
        "a successful retry left the failed-start check on the commit: {:?}",
        f.app.checks()
    );
}

#[tokio::test]
async fn a_missing_check_record_is_recovered_by_external_id() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "recover\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-recover",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let stored = f
        .server
        .state
        .store
        .runs_of_repo(&repo.id, &lorx_db::RunFilter::default(), 10)
        .await
        .unwrap();
    let run_id = stored[0].id.clone();
    let checks = wait_checks(&f.app).await;
    let check_id = checks[0].id;
    assert!(
        f.server
            .state
            .store
            .delete_github_check_run(&run_id)
            .await
            .unwrap()
    );

    finish_queued_job(&f).await;
    for _ in 0..80 {
        let checks = f.app.checks();
        if checks.len() == 1
            && checks[0].id == check_id
            && checks[0].status == "completed"
            && checks[0].conclusion.as_deref() == Some("success")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "recovered Check Run {check_id} did not complete: {:?}",
        f.app.checks()
    );
}

#[tokio::test]
async fn replacing_the_link_keeps_updates_on_the_original_check() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "orig\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-orig",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    let checks = wait_checks(&f.app).await;
    let check_id = checks[0].id;
    assert_eq!(checks[0].repo, "app");

    f.app.put_repo("acme", "other", &[("README.md", "other\n")]);
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "other",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await;
    assert_eq!(
        res.status(),
        200,
        "replace: {}",
        res.text().await.unwrap_or_default()
    );

    finish_queued_job(&f).await;
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.id == check_id)
            && check.repo == "app"
            && check.status == "completed"
            && check.conclusion.as_deref() == Some("success")
        {
            assert!(
                checks.iter().all(|c| c.repo == "app"),
                "a replacement link must not receive the old run's check: {checks:?}"
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "original Check Run {check_id} did not complete: {:?}",
        f.app.checks()
    );
}

#[tokio::test]
async fn a_failed_terminal_check_update_is_reconciled() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "recon\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-recon",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    let checks = wait_checks(&f.app).await;
    let check_id = checks[0].id;

    f.app.fail_check_updates(20);
    finish_queued_job(&f).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let mid = f.app.checks();
    let stuck = mid.iter().find(|c| c.id == check_id).unwrap();
    assert_ne!(
        stuck.conclusion.as_deref(),
        Some("success"),
        "updates were supposed to fail first: {stuck:?}"
    );

    f.app.fail_check_updates(0);
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.id == check_id)
            && check.status == "completed"
            && check.conclusion.as_deref() == Some("success")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!(
        "Check Run {check_id} was not reconciled: {:?}",
        f.app.checks()
    );
}

/// Reproduction for #175: a second push to the same branch must cancel the first run
/// while it is still queued. Jobs stay queued because no runner is registered.
#[tokio::test]
async fn a_newer_push_cancels_the_older_queued_run() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-old",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 1).await;

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-new",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 2).await;
    let older = wait_run_status(&f, &first, "cancelled").await;
    let newer = wait_run_status(&f, &second, "queued").await;
    assert_eq!(older["workflow"], "ci");
    assert_eq!(newer["workflow"], "ci");

    let older_n = older["number"].as_i64().unwrap();
    let newer_n = newer["number"].as_i64().unwrap();
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.head_sha == first)
            && check.status == "completed"
            && check.conclusion.as_deref() == Some("cancelled")
        {
            let summary = check.summary.clone().unwrap_or_default();
            assert!(
                summary.contains(&format!("Replaced by run #{newer_n} for ")),
                "{summary}"
            );
            assert_eq!(older_n + 1, newer_n);
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("older check was not cancelled: {:?}", f.app.checks());
}

/// When the replacing run does not exist yet, the cancelled check must still name it
/// once that run is created.
#[tokio::test]
async fn a_cancelled_check_names_the_replacing_run_once_it_exists() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-name-1",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 1).await;

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    let third = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "three\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-name-2",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &first, "cancelled").await;

    let res = post_webhook(
        &f.server,
        "push",
        "del-name-3",
        &push_payload(&third),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    let newer = wait_run_status(&f, &third, "queued").await;
    let newer_n = newer["number"].as_i64().unwrap();
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.head_sha == first)
            && check.conclusion.as_deref() == Some("cancelled")
        {
            let summary = check.summary.clone().unwrap_or_default();
            if summary.contains(&format!("Replaced by run #{newer_n} for ")) {
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "cancelled check did not name the replacing run: {:?}",
        f.app.checks()
    );
}

fn pr_payload(action: &str, number: u64, sha: &str, branch: &str, head_repo: &str) -> Value {
    json!({
        "action": action,
        "number": number,
        "pull_request": {
            "number": number,
            "head": {
                "sha": sha,
                "ref": branch,
                "repo": { "full_name": head_repo }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    })
}

#[tokio::test]
async fn a_late_webhook_never_cancels_the_newest_commit() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    // Newer commit first, then the older webhook: GitHub already has `second` as the tip.
    let res = post_webhook(
        &f.server,
        "push",
        "del-newer-first",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &second, "queued").await;

    let res = post_webhook(
        &f.server,
        "push",
        "del-older-late",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 2).await;
    wait_run_status(&f, &second, "queued").await;
    let newest = list_runs(&f)
        .await
        .into_iter()
        .find(|r| r["commit"] == second)
        .unwrap();
    assert_ne!(newest["status"], "cancelled", "{newest}");
}

#[tokio::test]
async fn a_repeated_delivery_does_not_cancel_the_newest_run() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "once\n")],
    );
    let body = push_payload(&sha);
    let res = post_webhook(&f.server, "push", "del-same", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &sha, "queued").await;
    let mut duplicate = false;
    for _ in 0..40 {
        let res = post_webhook(&f.server, "push", "del-same", &body, WEBHOOK_SECRET).await;
        if res.status() == 200 {
            duplicate = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(duplicate, "the repeated delivery was not treated as done");
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = list_runs(&f).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["status"], "queued");
}

#[tokio::test]
async fn two_pushes_at_once_leave_the_newest_run() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    let first_body = push_payload(&first);
    let second_body = push_payload(&second);
    let a = post_webhook(&f.server, "push", "del-once-a", &first_body, WEBHOOK_SECRET);
    let b = post_webhook(
        &f.server,
        "push",
        "del-once-b",
        &second_body,
        WEBHOOK_SECRET,
    );
    let (ra, rb) = tokio::join!(a, b);
    assert_eq!(ra.status(), 202);
    assert_eq!(rb.status(), 202);
    wait_run_count(&f, 2).await;
    wait_run_status(&f, &second, "queued").await;
    let newest = list_runs(&f)
        .await
        .into_iter()
        .find(|r| r["commit"] == second)
        .unwrap();
    assert_eq!(newest["status"], "queued", "{newest}");
}

#[tokio::test]
async fn cancellation_stays_on_the_same_branch_workflow_and_pull_request() {
    let f = fixture().await;
    link(&f).await;
    let main = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            (".lorx/actions/lint.yml", "lint: echo lint\n"),
            ("README.md", "main\n"),
        ],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-main",
        &push_payload(&main),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 2).await;

    let feature = f.app.put_repo_on(
        "acme",
        "app",
        "feature",
        &[
            (".lorx/actions/ci.yml", CI),
            (".lorx/actions/lint.yml", "lint: echo lint\n"),
            ("README.md", "feature\n"),
        ],
        Some(1),
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-feature",
        &push_payload_on("feature", &feature),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 4).await;

    let main2 = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            (".lorx/actions/lint.yml", "lint: echo lint\n"),
            ("README.md", "main2\n"),
        ],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-main2",
        &push_payload(&main2),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 6).await;
    wait_run_status(&f, &main, "cancelled").await;
    // The other workflow on main is cancelled too, each against its own newer run.
    let lint_old = list_runs(&f)
        .await
        .into_iter()
        .find(|r| r["commit"] == main && r["workflow"] == "lint")
        .unwrap();
    assert_eq!(lint_old["status"], "cancelled", "{lint_old}");
    // The feature branch is untouched.
    for run in list_runs(&f).await {
        if run["commit"] == feature {
            assert_eq!(run["status"], "queued", "{run}");
        }
    }
}

#[tokio::test]
async fn a_fork_pull_request_does_not_cancel_a_branch_of_the_same_name() {
    let f = fixture().await;
    link(&f).await;
    let branch = f.app.put_repo_on(
        "acme",
        "app",
        "feature",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "feature\n")],
        Some(2),
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-feature-branch",
        &push_payload_on("feature", &branch),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &branch, "queued").await;

    let fork = f.app.put_repo_on(
        "acme",
        "app",
        "fork-head",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "fork\n")],
        Some(2),
    );
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-fork-feature",
        &pr_payload("opened", 2, &fork, "feature", "contributor/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 2).await;
    wait_run_status(&f, &branch, "queued").await;
    wait_run_status(&f, &fork, "queued").await;
}

#[tokio::test]
async fn a_disabled_link_does_not_cancel_running_work() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-before-off",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &first, "queued").await;

    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
                "enabled": false
            })),
        )
        .await;
    assert_eq!(res.status(), 200);

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-while-off",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(500)).await;
    wait_run_status(&f, &first, "queued").await;
    assert_eq!(list_runs(&f).await.len(), 1);
}

#[tokio::test]
async fn cancel_in_progress_false_keeps_the_older_run() {
    let f = fixture().await;
    link(&f).await;
    let yaml = "cancel_in_progress: false\nlint: echo lint\n";
    let first = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", yaml)]);
    let res = post_webhook(
        &f.server,
        "push",
        "del-keep-1",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &first, "queued").await;
    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", yaml), ("README.md", "two\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-keep-2",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_count(&f, 2).await;
    wait_run_status(&f, &first, "queued").await;
    wait_run_status(&f, &second, "queued").await;
}

#[tokio::test]
async fn a_pull_request_synchronize_cancels_the_older_head_and_close_cancels_the_rest() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr1\n")],
    );
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-1",
        &pr_payload("opened", 1, &first, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &first, "queued").await;

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr2\n")],
    );
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-2",
        &pr_payload("synchronize", 1, &second, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &first, "cancelled").await;
    wait_run_status(&f, &second, "queued").await;

    f.app.set_pull_state("acme", "app", 1, "closed");
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-close",
        &pr_payload("closed", 1, &second, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &second, "cancelled").await;
}

/// A cancelled run can keep both a pending replacement name and a closed-pull-request
/// reason when the name was written before the cancel finished. After the closed-PR
/// summary is on the check, reconciliation must stop updating GitHub.
#[tokio::test]
async fn a_closed_pull_request_stops_retrying_a_pending_replacement_name() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr-close\n")],
    );
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-pending-open",
        &pr_payload("opened", 1, &sha, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &sha, "queued").await;
    wait_checks(&f.app).await;

    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let run = f
        .server
        .state
        .store
        .runs_of_repo(
            &repo.id,
            &lorx_db::RunFilter {
                commit: Some(sha.clone()),
                ..Default::default()
            },
            10,
        )
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("pull request run");
    // The replacement name landed, and the cancel that should have followed did not.
    f.server
        .state
        .store
        .revise_run_trigger_detail(&run.id, |raw| {
            let mut detail: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
            detail["superseded_by"] = json!({
                "commit": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "number": 99,
                "named": false,
            });
            detail.to_string()
        })
        .await
        .unwrap();

    f.app.set_pull_state("acme", "app", 1, "closed");
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-pending-close",
        &pr_payload("closed", 1, &sha, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &sha, "cancelled").await;

    let mut closed = false;
    for _ in 0..80 {
        let checks = f.app.checks();
        if let Some(check) = checks.iter().find(|c| c.head_sha == sha)
            && check.conclusion.as_deref() == Some("cancelled")
            && check
                .summary
                .as_deref()
                .is_some_and(|s| s.contains("Pull request 1 was closed."))
        {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(closed, "closed check: {:?}", f.app.checks());

    // One reconciliation pass may still finish the pending name. A later pass must not.
    tokio::time::sleep(Duration::from_secs(6)).await;
    let updates = f.app.check_updates();
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(
        f.app.check_updates(),
        updates,
        "a closed pull request kept updating its cancelled check: {:?}",
        f.app.checks()
    );
    let stored = f
        .server
        .state
        .store
        .run_by_id(&run.id)
        .await
        .unwrap()
        .unwrap();
    let detail: Value = serde_json::from_str(&stored.trigger_detail).unwrap();
    assert_eq!(detail["closed_pr"], 1);
    assert_eq!(detail["superseded_by"]["named"], true);
    let summary = f
        .app
        .checks()
        .into_iter()
        .find(|c| c.head_sha == sha)
        .and_then(|c| c.summary)
        .unwrap_or_default();
    assert!(summary.contains("Pull request 1 was closed."), "{summary}");
}

#[tokio::test]
async fn a_newer_push_cancels_a_running_run() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "run1\n")],
    );
    post_webhook(
        &f.server,
        "push",
        "del-running-1",
        &push_payload(&first),
        WEBHOOK_SECRET,
    )
    .await;
    wait_run_status(&f, &first, "queued").await;

    let token_res = f
        .anna
        .post("/api/v1/user/runners/registration-token", json!({}))
        .await;
    let token = token_res.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let registered: Value = reqwest::Client::new()
        .post(f.server.url("/api/v1/runner/register"))
        .json(&json!({
            "token": token,
            "name": "github-ci",
            "labels": ["fast"],
            "os": "linux",
            "arch": "x64",
            "version": "t"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let credential = registered["credential"].as_str().unwrap();
    let mut leased = false;
    for _ in 0..40 {
        let res = reqwest::Client::new()
            .post(f.server.url("/api/v1/runner/lease"))
            .bearer_auth(credential)
            .json(&json!({
                "labels": [],
                "os": "linux",
                "arch": "x64",
                "version": "t",
                "wait_secs": 1
            }))
            .send()
            .await
            .unwrap();
        if res.status() == 200 {
            leased = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(leased, "the first run never started");
    wait_run_status(&f, &first, "running").await;

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "run2\n")],
    );
    post_webhook(
        &f.server,
        "push",
        "del-running-2",
        &push_payload(&second),
        WEBHOOK_SECRET,
    )
    .await;
    wait_run_status(&f, &first, "cancelled").await;
    wait_run_status(&f, &second, "queued").await;
}

async fn wait_run_attempt(f: &Fixture, attempt: i64) -> Value {
    for _ in 0..80 {
        let runs = f
            .anna
            .get("/api/v1/repos/anna/app/runs")
            .await
            .json::<Value>()
            .await
            .unwrap();
        if let Some(run) = runs["items"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["attempt"] == attempt))
        {
            return run.clone();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no run at attempt {attempt}");
}

fn check_run_rerequest(check_id: i64, sha: &str) -> Value {
    json!({
        "action": "rerequested",
        "check_run": {
            "id": check_id,
            "head_sha": sha,
            "app": { "id": 42 }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    })
}

/// Reproduction for #176: Re-run on a GitHub check currently does nothing.
#[tokio::test]
async fn rerequesting_a_check_reruns_that_lorx_run() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "rerun\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-rerun-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let checks = wait_checks(&f.app).await;
    let check_id = checks[0].id;
    for _ in 0..80 {
        if f.app
            .checks()
            .iter()
            .any(|c| c.id == check_id && c.status == "completed")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let res = post_webhook(
        &f.server,
        "check_run",
        "del-rerequest",
        &check_run_rerequest(check_id, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    let run = wait_run_attempt(&f, 2).await;
    assert_eq!(run["status"], "queued");
    for _ in 0..80 {
        if f.app
            .checks()
            .iter()
            .any(|c| c.id == check_id && c.status == "queued")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("check did not go back to queued: {:?}", f.app.checks());
}

#[tokio::test]
async fn a_repeated_rerequest_starts_one_rerun() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-rr-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let check_id = wait_checks(&f.app).await[0].id;
    let body = check_run_rerequest(check_id, &sha);
    let res = post_webhook(&f.server, "check_run", "del-rr-once", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 202);
    wait_run_attempt(&f, 2).await;
    finish_queued_job(&f).await;
    let res = post_webhook(&f.server, "check_run", "del-rr-once", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 200);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let run = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(run["items"][0]["attempt"], 2);
}

#[tokio::test]
async fn rerequesting_the_suite_reruns_every_lorx_run_on_the_commit() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            (".lorx/actions/lint.yml", "lint: echo lint\n"),
        ],
    );
    post_webhook(
        &f.server,
        "push",
        "del-suite-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    finish_queued_job(&f).await;
    let body = json!({
        "action": "rerequested",
        "check_suite": { "head_sha": sha, "app": { "id": 42 } },
        "repository": { "name": "app", "owner": { "login": "acme" } },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "check_suite",
        "del-suite-rr",
        &body,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    for _ in 0..80 {
        let runs = f
            .anna
            .get("/api/v1/repos/anna/app/runs")
            .await
            .json::<Value>()
            .await
            .unwrap();
        let items = runs["items"].as_array().cloned().unwrap_or_default();
        if items.len() == 2 && items.iter().all(|r| r["attempt"] == 2) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("suite rerequest did not rerun both workflows");
}

#[tokio::test]
async fn a_rerequest_for_an_unknown_check_is_ignored() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-unk-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let res = post_webhook(
        &f.server,
        "check_run",
        "del-unk",
        &check_run_rerequest(1, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"][0]["attempt"], 1);
}

#[tokio::test]
async fn a_disabled_link_ignores_a_check_rerequest() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-off-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let check_id = wait_checks(&f.app).await[0].id;
    let res = f
        .anna
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
                "enabled": false
            })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let res = post_webhook(
        &f.server,
        "check_run",
        "del-off-rr",
        &check_run_rerequest(check_id, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"][0]["attempt"], 1);
}

#[tokio::test]
async fn a_fork_rerequest_still_does_not_trust_the_head_for_secrets() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "fork\n")],
    );
    let body = json!({
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "head": {
                "sha": sha,
                "ref": "feature",
                "repo": { "full_name": "contributor/app" }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    });
    post_webhook(
        &f.server,
        "pull_request",
        "del-fork-rr",
        &body,
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let check_id = wait_checks(&f.app).await[0].id;
    post_webhook(
        &f.server,
        "check_run",
        "del-fork-rerequest",
        &check_run_rerequest(check_id, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_run_attempt(&f, 2).await;
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let dir = f.server.state.data.repo(&repo.id);
    assert!(
        !lorx_server::git::on_branch_or_tag(&dir, &sha)
            .await
            .unwrap(),
        "fork pull request heads stay untrusted after a re-run"
    );
}

#[tokio::test]
async fn a_suspended_installation_ignores_a_check_rerequest() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-sus-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let check_id = wait_checks(&f.app).await[0].id;
    f.app.suspend(INSTALLATION_ID, true);
    let suspend = json!({
        "action": "suspend",
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "installation",
        "del-sus",
        &suspend,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let res = post_webhook(
        &f.server,
        "check_run",
        "del-sus-rr",
        &check_run_rerequest(check_id, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"][0]["attempt"], 1);
}

#[tokio::test]
async fn a_removed_installation_ignores_a_check_rerequest() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-rm-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let check_id = wait_checks(&f.app).await[0].id;
    f.app.uninstall(INSTALLATION_ID);
    let removed = json!({
        "action": "deleted",
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "installation",
        "del-rm",
        &removed,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let res = post_webhook(
        &f.server,
        "check_run",
        "del-rm-rr",
        &check_run_rerequest(check_id, &sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"][0]["attempt"], 1);
}

#[tokio::test]
async fn another_apps_suite_rerequest_is_ignored() {
    let f = fixture().await;
    link(&f).await;
    let sha = f
        .app
        .put_repo("acme", "app", &[(".lorx/actions/ci.yml", CI)]);
    post_webhook(
        &f.server,
        "push",
        "del-other-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    let body = json!({
        "action": "rerequested",
        "check_suite": { "head_sha": sha, "app": { "id": 99 } },
        "repository": { "name": "app", "owner": { "login": "acme" } },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "check_suite",
        "del-other-suite",
        &body,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let runs = f
        .anna
        .get("/api/v1/repos/anna/app/runs")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(runs["items"][0]["attempt"], 1);
}

const COMMENT_MARK: &str = "<!-- lorx:pr-status -->";

async fn wait_comment(app: &MockGitHubApp) -> lorx_testkit::RecordedComment {
    for _ in 0..120 {
        let comments = app.comments();
        if let Some(comment) = comments
            .into_iter()
            .find(|c| c.body.contains(COMMENT_MARK) && c.user != "human")
        {
            return comment;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no Lorx pull request comment: {:?}", app.comments());
}

async fn wait_comment_body(app: &MockGitHubApp, needle: &str) -> lorx_testkit::RecordedComment {
    for _ in 0..120 {
        if let Some(comment) = app
            .comments()
            .into_iter()
            .find(|c| c.body.contains(COMMENT_MARK) && c.body.contains(needle) && c.user != "human")
        {
            return comment;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "no Lorx comment containing {needle:?}: {:?}",
        app.comments()
    );
}

async fn wait_check_done(app: &MockGitHubApp, sha: &str, conclusion: &str) {
    for _ in 0..80 {
        if app.checks().iter().any(|c| {
            c.head_sha == sha
                && c.status == "completed"
                && c.conclusion.as_deref() == Some(conclusion)
        }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "no completed {conclusion} check for {sha}: {:?}",
        app.checks()
    );
}

fn lorx_comments(app: &MockGitHubApp) -> Vec<lorx_testkit::RecordedComment> {
    app.comments()
        .into_iter()
        .filter(|c| c.body.contains(COMMENT_MARK) && c.user != "human")
        .collect()
}

async fn open_pr(f: &Fixture, delivery: &str, sha: &str, action: &str) {
    let res = post_webhook(
        &f.server,
        "pull_request",
        delivery,
        &pr_payload(action, 1, sha, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
}

#[tokio::test]
async fn a_failed_pull_request_posts_one_status_comment() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "fail\n")],
    );
    open_pr(&f, "del-pr-fail", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "failure").await;
    let comment = wait_comment(&f.app).await;
    assert_eq!(lorx_comments(&f.app).len(), 1);
    assert!(comment.body.contains(&sha[..7]), "{}", comment.body);
    assert!(
        comment.body.contains("failed") && comment.body.contains("unit"),
        "{}",
        comment.body
    );
    assert!(comment.body.contains("exit code 1"), "{}", comment.body);
    assert!(
        comment.body.contains("/anna/app/actions/runs/"),
        "{}",
        comment.body
    );
}

#[tokio::test]
async fn a_later_push_edits_the_same_status_comment() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "one\n")],
    );
    open_pr(&f, "del-pr-edit-1", &first, "opened").await;
    wait_run_status(&f, &first, "queued").await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    let original = wait_comment(&f.app).await;
    assert!(original.body.contains(&first[..7]), "{}", original.body);

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "two\n")],
    );
    open_pr(&f, "del-pr-edit-2", &second, "synchronize").await;
    wait_run_status(&f, &second, "queued").await;
    finish_queued_job(&f).await;
    wait_check_done(&f.app, &second, "success").await;
    let updated = wait_comment_body(&f.app, &second[..7]).await;
    assert_eq!(
        updated.id, original.id,
        "the same comment is edited in place"
    );
    assert_eq!(f.app.comment_creates(), 1);
    assert!(f.app.comment_updates() >= 1);
    assert_eq!(lorx_comments(&f.app).len(), 1);
    assert!(
        updated.body.contains("passed") || updated.body.contains("✅"),
        "{}",
        updated.body
    );
}

#[tokio::test]
async fn a_passing_pull_request_without_preview_or_findings_stays_silent() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "ok\n")],
    );
    open_pr(&f, "del-pr-silent", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    wait_check_done(&f.app, &sha, "success").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(lorx_comments(&f.app).is_empty(), "{:?}", f.app.comments());
    assert_eq!(f.app.comment_creates(), 0);
}

#[tokio::test]
async fn a_preview_link_posts_a_comment_on_a_passing_pull_request() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "preview\n")],
    );
    open_pr(&f, "del-pr-preview", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "passed",
            "result": {
                "steps": [{ "name": "lint", "outcome": "passed", "seconds": 0.1 }],
                "preview": "https://my-app-pr-42.example.dev"
            }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "success").await;
    let comment = wait_comment(&f.app).await;
    assert!(
        comment.body.contains("https://my-app-pr-42.example.dev"),
        "{}",
        comment.body
    );
}

#[tokio::test]
async fn review_findings_are_included_when_the_change_has_them() {
    let f = fixture().await;
    link(&f).await;
    f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            ("src/a.rs", "fn f() {\n    tracing::info!(\"ok\");\n}\n"),
        ],
    );
    let sha = f.app.put_repo_on(
        "acme",
        "app",
        "feature",
        &[
            (".lorx/actions/ci.yml", CI),
            (
                "src/a.rs",
                "fn f(token: &str) {\n    tracing::info!(\"a {token}\");\n}\n",
            ),
        ],
        Some(1),
    );
    open_pr(&f, "del-pr-review", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    wait_check_done(&f.app, &sha, "success").await;
    let comment = wait_comment(&f.app).await;
    assert!(
        comment.body.to_lowercase().contains("review") && comment.body.contains("finding"),
        "{}",
        comment.body
    );
}

#[tokio::test]
async fn repeated_and_concurrent_webhooks_leave_one_status_comment() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "once\n")],
    );
    let body = pr_payload("opened", 1, &sha, "feature", "acme/app");
    let a = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-once-a",
        &body,
        WEBHOOK_SECRET,
    );
    let b = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-once-b",
        &body,
        WEBHOOK_SECRET,
    );
    let (ra, rb) = tokio::join!(a, b);
    assert_eq!(ra.status(), 202);
    assert_eq!(rb.status(), 202);
    wait_runs(&f).await;
    // Finish every queued job the concurrent deliveries started.
    for _ in 0..4 {
        let queued = list_runs(&f)
            .await
            .into_iter()
            .any(|r| r["status"] == "queued" || r["status"] == "running");
        if !queued {
            break;
        }
        finish_queued_job_with(
            &f,
            json!({
                "outcome": "failed",
                "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
            }),
        )
        .await;
    }
    wait_comment(&f.app).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(lorx_comments(&f.app).len(), 1, "{:?}", f.app.comments());
    assert_eq!(f.app.comment_creates(), 1);

    let mut duplicate = false;
    for _ in 0..40 {
        let again = post_webhook(
            &f.server,
            "pull_request",
            "del-pr-once-a",
            &body,
            WEBHOOK_SECRET,
        )
        .await;
        if again.status() == 200 {
            duplicate = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        duplicate,
        "a repeated delivery is acknowledged as a duplicate"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(lorx_comments(&f.app).len(), 1);
    assert_eq!(f.app.comment_creates(), 1);
}

#[tokio::test]
async fn missing_pull_request_write_permission_does_not_fail_the_check() {
    let f = fixture().await;
    link(&f).await;
    f.app.deny_pr_write(true);
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "deny\n")],
    );
    open_pr(&f, "del-pr-403", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "failure").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(f.app.comments().is_empty(), "{:?}", f.app.comments());
    let run = wait_run_status(&f, &sha, "failed").await;
    assert_eq!(run["status"], "failed");
}

#[tokio::test]
async fn a_failed_comment_write_is_retried_without_a_second_comment() {
    let f = fixture().await;
    link(&f).await;
    f.app.fail_comment_writes(2);
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "retry\n")],
    );
    open_pr(&f, "del-pr-retry", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "failure").await;
    let comment = wait_comment(&f.app).await;
    assert!(comment.body.contains(&sha[..7]), "{}", comment.body);
    assert_eq!(lorx_comments(&f.app).len(), 1);
    assert_eq!(f.app.comment_creates(), 1);
}

#[tokio::test]
async fn a_fork_pull_request_comment_does_not_include_secrets_or_log_text() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            ("README.md", "fork-comment\n"),
        ],
    );
    let body = json!({
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "head": {
                "sha": sha,
                "ref": "feature",
                "repo": { "full_name": "contributor/app" }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "private": true,
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-fork-comment",
        &body,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": {
                "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }],
                "error": "leaked ghs_thisisnotarealtokenvalue and s3cret-deploy-token-value"
            }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "failure").await;
    let comment = wait_comment(&f.app).await;
    assert!(
        !comment.body.contains("ghs_thisisnotarealtokenvalue"),
        "{}",
        comment.body
    );
    assert!(
        !comment.body.contains("s3cret-deploy-token-value"),
        "{}",
        comment.body
    );
    assert!(!comment.body.contains("leaked"), "{}", comment.body);
}

#[tokio::test]
async fn a_failed_comment_compares_duration_with_main_when_available() {
    let f = fixture().await;
    link(&f).await;
    let main = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "main\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-main-pass",
        &push_payload(&main),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &main, "queued").await;
    finish_queued_job(&f).await;
    wait_check_done(&f.app, &main, "success").await;

    let sha = f.app.put_repo_on(
        "acme",
        "app",
        "feature",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr\n")],
        Some(1),
    );
    open_pr(&f, "del-pr-timing", &sha, "opened").await;
    wait_run_status(&f, &sha, "queued").await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.2, "code": 1 }] }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "failure").await;
    let comment = wait_comment(&f.app).await;
    assert!(
        comment.body.contains("main"),
        "timing should compare with main: {}",
        comment.body
    );
}

fn pr_payload_into(
    action: &str,
    number: u64,
    sha: &str,
    branch: &str,
    head_repo: &str,
    base: &str,
) -> Value {
    let mut body = pr_payload(action, number, sha, branch, head_repo);
    body["pull_request"]["base"]["ref"] = json!(base);
    body
}

#[tokio::test]
async fn a_pull_request_into_release_is_reviewed_against_release() {
    let f = fixture().await;
    link(&f).await;
    f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            ("src/a.rs", "fn f() {\n    tracing::info!(\"ok\");\n}\n"),
        ],
    );
    f.app.put_repo_on(
        "acme",
        "app",
        "release",
        &[
            (".lorx/actions/ci.yml", CI),
            (
                "src/a.rs",
                "fn f(token: &str) {\n    tracing::info!(\"a {token}\");\n}\n",
            ),
        ],
        None,
    );
    let sha = f.app.put_repo_on(
        "acme",
        "app",
        "feature",
        &[
            (".lorx/actions/ci.yml", CI),
            (
                "src/a.rs",
                "fn f(token: &str) {\n    tracing::info!(\"a {token}\");\n}\n",
            ),
            ("README.md", "release-pr\n"),
        ],
        Some(1),
    );
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-release",
        &pr_payload_into("opened", 1, &sha, "feature", "acme/app", "release"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    finish_queued_job(&f).await;
    wait_check_done(&f.app, &sha, "success").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        lorx_comments(&f.app).is_empty(),
        "reviewing against main would invent findings: {:?}",
        f.app.comments()
    );
}

#[tokio::test]
async fn a_cancelled_run_does_not_rewrite_the_comment_as_passed() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "cancel\n")],
    );
    open_pr(&f, "del-pr-cancel-comment", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_comment(&f.app).await;

    let next = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "cancel2\n")],
    );
    open_pr(&f, "del-pr-cancel-sync", &next, "synchronize").await;
    wait_run_status(&f, &next, "queued").await;
    f.app.set_pull_state("acme", "app", 1, "closed");
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-pr-cancel-close",
        &pr_payload("closed", 1, &next, "feature", "acme/app"),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_run_status(&f, &next, "cancelled").await;
    let comment = wait_comment_body(&f.app, "cancelled").await;
    assert!(
        !comment.body.contains("passed"),
        "cancelled must not look passed: {}",
        comment.body
    );
}

#[tokio::test]
async fn a_preview_url_drops_query_and_fragment_secrets() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", CI),
            ("README.md", "preview-secret\n"),
        ],
    );
    open_pr(&f, "del-pr-preview-secret", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "passed",
            "result": {
                "steps": [{ "name": "lint", "outcome": "passed", "seconds": 0.1 }],
                "preview": "https://my-app-pr-42.example.dev/ok?token=ghs_thisisnotarealtokenvalue#access_token=secret"
            }
        }),
    )
    .await;
    wait_check_done(&f.app, &sha, "success").await;
    let comment = wait_comment(&f.app).await;
    assert!(
        comment.body.contains("https://my-app-pr-42.example.dev/ok"),
        "{}",
        comment.body
    );
    assert!(
        !comment.body.contains("ghs_thisisnotarealtokenvalue"),
        "{}",
        comment.body
    );
    assert!(!comment.body.contains("access_token"), "{}", comment.body);
    assert!(!comment.body.contains("token="), "{}", comment.body);
}

#[tokio::test]
async fn reconcile_does_not_patch_an_unchanged_comment() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "noop\n")],
    );
    open_pr(&f, "del-pr-noop", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_comment(&f.app).await;
    let updates = f.app.comment_updates();
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(
        f.app.comment_updates(),
        updates,
        "idle reconcile must not PATCH an unchanged comment"
    );
}

#[tokio::test]
async fn a_deleted_status_comment_is_recreated() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "deleted\n")],
    );
    open_pr(&f, "del-pr-deleted", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    let original = wait_comment(&f.app).await;
    f.app.delete_comment(original.id);
    let restored = wait_comment(&f.app).await;
    assert_ne!(restored.id, original.id);
    assert!(restored.body.contains(&sha[..7]), "{}", restored.body);
}

#[tokio::test]
async fn a_human_comment_quoting_the_marker_is_not_adopted() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "human\n")],
    );
    let human = f.app.put_human_comment(
        "acme",
        "app",
        1,
        &format!("{COMMENT_MARK}\nplease look at this"),
    );
    open_pr(&f, "del-pr-human", &sha, "opened").await;
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    let comment = wait_comment(&f.app).await;
    assert_ne!(comment.id, human);
    let kept = f
        .app
        .comments()
        .into_iter()
        .find(|c| c.id == human)
        .expect("human comment");
    assert!(kept.body.contains("please look at this"), "{}", kept.body);
}

#[tokio::test]
async fn a_fork_step_name_cannot_mention_github_users() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "mention\n")],
    );
    let body = json!({
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "head": {
                "sha": sha,
                "ref": "feature",
                "repo": { "full_name": "contributor/app" }
            },
            "base": { "ref": "main" }
        },
        "repository": {
            "name": "app",
            "owner": { "login": "acme" }
        },
        "installation": { "id": INSTALLATION_ID }
    });
    let res = post_webhook(
        &f.server,
        "pull_request",
        "del-fork-mention",
        &body,
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    wait_runs(&f).await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "@victim", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    let comment = wait_comment(&f.app).await;
    assert!(
        comment.body.contains("`@victim`") || comment.body.contains("` @victim`"),
        "mention must be neutralized: {}",
        comment.body
    );
    assert!(
        !comment.body.contains(" @victim ") && !comment.body.ends_with("@victim"),
        "{}",
        comment.body
    );
}

#[tokio::test]
async fn an_older_commit_does_not_overwrite_a_newer_comment() {
    let f = fixture().await;
    link(&f).await;
    let first = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "old\n")],
    );
    open_pr(&f, "del-pr-stale-1", &first, "opened").await;
    wait_run_status(&f, &first, "queued").await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    wait_comment_body(&f.app, &first[..7]).await;

    let second = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "new\n")],
    );
    open_pr(&f, "del-pr-stale-2", &second, "synchronize").await;
    wait_run_status(&f, &second, "queued").await;
    finish_queued_job_with(
        &f,
        json!({
            "outcome": "failed",
            "result": { "steps": [{ "name": "unit", "outcome": "failed", "seconds": 0.1, "code": 1 }] }
        }),
    )
    .await;
    let comment = wait_comment_body(&f.app, &second[..7]).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let latest = wait_comment(&f.app).await;
    assert_eq!(latest.id, comment.id);
    assert!(
        latest.body.contains(&second[..7]),
        "older commit overwrote the comment: {}",
        latest.body
    );
    assert!(
        !latest.body.contains(&first[..7]),
        "older commit overwrote the comment: {}",
        latest.body
    );
}
