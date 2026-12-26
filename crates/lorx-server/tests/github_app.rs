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

async fn link(f: &Fixture) {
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
    json!({
        "ref": "refs/heads/main",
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

    let res = post_webhook(&f.server, "push", "del-1", &body, WEBHOOK_SECRET).await;
    assert_eq!(res.status(), 200);
    let again: Value = res.json().await.unwrap();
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
    let _ = &f.pem;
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
            "head": { "sha": sha, "ref": "feature" },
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
}

#[tokio::test]
async fn a_disabled_link_ignores_pushes() {
    let f = fixture().await;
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
