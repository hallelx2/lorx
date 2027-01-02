//! External GitHub checks, commit statuses and deployments, shown in Lorx beside Lorx's own
//! runs. Linear issue keys in a change request's title, body or branch become links.

use std::time::Duration;

use lorx_testkit::{
    APP_ID, INSTALLATION_ID, MockGitHubApp, TestServer, ValueCheck, ValueDeployment, ValueStatus,
    WEBHOOK_SECRET, require_git,
};
use serde_json::{Value, json};

const CI: &str = "\
lint: echo lint
";

struct Fixture {
    server: TestServer,
    anna: lorx_testkit::WebClient,
    app: MockGitHubApp,
}

async fn fixture() -> Fixture {
    fixture_with_visibility("private").await
}

async fn fixture_with_visibility(visibility: &str) -> Fixture {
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
            json!({ "name": "app", "visibility": visibility }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, app }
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
    link_github_account(f, "anna", "anna").await;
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

fn cloudflare_check(sha: &str) -> ValueCheck {
    ValueCheck {
        id: 501,
        owner: "acme".into(),
        repo: "app".into(),
        name: "Cloudflare Pages".into(),
        head_sha: sha.into(),
        status: "completed".into(),
        conclusion: Some("success".into()),
        details_url: Some("https://dash.cloudflare.example/pages/app".into()),
        html_url: Some("https://github.example/acme/app/runs/501".into()),
        app_id: 777,
        app_slug: "cloudflare-pages".into(),
        app_name: "Cloudflare Pages".into(),
    }
}

fn vercel_status(sha: &str) -> ValueStatus {
    ValueStatus {
        id: 601,
        owner: "acme".into(),
        repo: "app".into(),
        sha: sha.into(),
        context: "vercel".into(),
        state: "success".into(),
        target_url: Some("https://vercel.example/deploy/abc".into()),
        description: Some("Deployment has completed".into()),
    }
}

fn vercel_deployment(sha: &str) -> ValueDeployment {
    ValueDeployment {
        id: 701,
        owner: "acme".into(),
        repo: "app".into(),
        sha: sha.into(),
        environment: "Preview".into(),
        creator: "vercel[bot]".into(),
        status: "success".into(),
        environment_url: Some("https://app-git-feature.vercel.example".into()),
        log_url: Some("https://vercel.example/deploy/abc".into()),
    }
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

async fn wait_commit_checks(f: &Fixture, sha: &str) -> Value {
    for _ in 0..80 {
        let res = f
            .anna
            .get(&format!("/api/v1/repos/anna/app/commits/{sha}/checks"))
            .await;
        if res.status() == 200 {
            let v: Value = res.json().await.unwrap();
            let checks = v["checks"].as_array().map(|a| a.len()).unwrap_or(0);
            let deployments = v["deployments"].as_array().map(|a| a.len()).unwrap_or(0);
            if checks + deployments > 0 {
                return v;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let res = f
        .anna
        .get(&format!("/api/v1/repos/anna/app/commits/{sha}/checks"))
        .await;
    panic!(
        "external checks did not appear: {} {}",
        res.status(),
        res.text().await.unwrap_or_default()
    );
}

fn names(items: &Value) -> Vec<String> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap_or("").to_owned())
        .collect()
}

#[tokio::test]
async fn a_push_surfaces_cloudflare_and_vercel_beside_lorx_checks() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "ext\n")],
    );
    f.app.put_external_check(cloudflare_check(&sha));
    f.app.put_status(vercel_status(&sha));
    f.app.put_deployment(vercel_deployment(&sha));

    let res = post_webhook(
        &f.server,
        "push",
        "del-ext",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["workflow"], "ci");

    let report = wait_commit_checks(&f, &sha).await;
    let check_names = names(&report["checks"]);
    assert!(
        check_names.iter().any(|n| n == "Cloudflare Pages"),
        "{check_names:?}"
    );
    assert!(check_names.iter().any(|n| n == "vercel"), "{check_names:?}");
    let cloudflare = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Cloudflare Pages")
        .unwrap();
    assert_eq!(cloudflare["provider"], "Cloudflare Pages");
    assert_eq!(cloudflare["status"], "completed");
    assert_eq!(cloudflare["conclusion"], "success");
    assert_eq!(
        cloudflare["details_url"],
        "https://dash.cloudflare.example/pages/app"
    );
    let deploy = &report["deployments"][0];
    assert_eq!(deploy["environment"], "Preview");
    assert_eq!(deploy["provider"], "vercel[bot]");
    assert_eq!(
        deploy["environment_url"],
        "https://app-git-feature.vercel.example"
    );

    let commit: Value = f
        .anna
        .get(&format!("/api/v1/repos/anna/app/commits/{sha}"))
        .await
        .json()
        .await
        .unwrap();
    assert!(
        names(&commit["checks"]["checks"])
            .iter()
            .any(|n| n == "Cloudflare Pages"),
        "{commit}"
    );

    let number = runs["items"][0]["number"].as_i64().unwrap();
    let run: Value = f
        .anna
        .get(&format!("/api/v1/repos/anna/app/runs/{number}"))
        .await
        .json()
        .await
        .unwrap();
    assert!(
        names(&run["checks"]["checks"])
            .iter()
            .any(|n| n == "Cloudflare Pages"),
        "{run}"
    );
}

#[tokio::test]
async fn lorx_own_check_runs_are_not_imported_back() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "own\n")],
    );
    f.app.put_external_check(cloudflare_check(&sha));
    post_webhook(
        &f.server,
        "push",
        "del-own",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    for _ in 0..80 {
        if !f.app.checks().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        !f.app.checks().is_empty(),
        "Lorx should have posted a check"
    );

    let report = wait_commit_checks(&f, &sha).await;
    let check_names = names(&report["checks"]);
    assert!(
        check_names.iter().any(|n| n == "Cloudflare Pages"),
        "{check_names:?}"
    );
    assert!(
        check_names.iter().all(|n| !n.starts_with("Lorx")),
        "Lorx's own checks must not be imported: {check_names:?}"
    );
}

#[tokio::test]
async fn check_run_and_status_webhooks_update_without_duplicating() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "hook\n")],
    );
    post_webhook(
        &f.server,
        "push",
        "del-hook-push",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;

    let created = json!({
        "action": "created",
        "check_run": {
            "id": 501,
            "name": "Cloudflare Pages",
            "head_sha": sha,
            "status": "in_progress",
            "conclusion": null,
            "details_url": "https://dash.cloudflare.example/pages/app",
            "html_url": "https://github.example/acme/app/runs/501",
            "app": { "id": 777, "slug": "cloudflare-pages", "name": "Cloudflare Pages" }
        },
        "repository": { "name": "app", "owner": { "login": "acme" } },
        "installation": { "id": INSTALLATION_ID }
    });
    assert_eq!(
        post_webhook(&f.server, "check_run", "del-cf-1", &created, WEBHOOK_SECRET)
            .await
            .status(),
        202
    );
    let mut done = created.clone();
    done["action"] = json!("completed");
    done["check_run"]["status"] = json!("completed");
    done["check_run"]["conclusion"] = json!("success");
    assert_eq!(
        post_webhook(&f.server, "check_run", "del-cf-2", &done, WEBHOOK_SECRET)
            .await
            .status(),
        202
    );
    let mut report = wait_commit_checks(&f, &sha).await;
    for _ in 0..80 {
        let done = report["checks"].as_array().is_some_and(|a| {
            a.iter()
                .any(|c| c["name"] == "Cloudflare Pages" && c["status"] == "completed")
        });
        if done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        report = f
            .anna
            .get(&format!("/api/v1/repos/anna/app/commits/{sha}/checks"))
            .await
            .json()
            .await
            .unwrap();
    }
    // The same delivery id is ignored once that delivery has finished.
    let mut duplicate = 0;
    for _ in 0..80 {
        duplicate = post_webhook(&f.server, "check_run", "del-cf-2", &done, WEBHOOK_SECRET)
            .await
            .status()
            .as_u16();
        if duplicate == 200 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(duplicate, 200);
    let mut stale = created.clone();
    stale["check_run"]["status"] = json!("queued");
    assert_eq!(
        post_webhook(
            &f.server,
            "check_run",
            "del-cf-stale",
            &stale,
            WEBHOOK_SECRET
        )
        .await
        .status(),
        202
    );

    let status = json!({
        "sha": sha,
        "state": "success",
        "context": "vercel",
        "target_url": "https://vercel.example/deploy/abc",
        "description": "Deployment has completed",
        "id": 601,
        "repository": { "name": "app", "owner": { "login": "acme" } },
        "installation": { "id": INSTALLATION_ID }
    });
    assert_eq!(
        post_webhook(&f.server, "status", "del-vercel", &status, WEBHOOK_SECRET)
            .await
            .status(),
        202
    );

    let report = wait_commit_checks(&f, &sha).await;
    let checks = report["checks"].as_array().unwrap();
    let cloudflare: Vec<_> = checks
        .iter()
        .filter(|c| c["name"] == "Cloudflare Pages")
        .collect();
    assert_eq!(cloudflare.len(), 1, "{checks:?}");
    assert_eq!(cloudflare[0]["status"], "completed");
    assert_eq!(cloudflare[0]["conclusion"], "success");
}

#[tokio::test]
async fn a_private_repository_hides_external_checks_from_signed_out_visitors() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "priv\n")],
    );
    f.app.put_external_check(cloudflare_check(&sha));
    f.app.put_deployment(vercel_deployment(&sha));
    post_webhook(
        &f.server,
        "push",
        "del-priv",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    wait_runs(&f).await;
    let _ = wait_commit_checks(&f, &sha).await;

    let res = f
        .server
        .http()
        .get(
            f.server
                .url(&format!("/api/v1/repos/anna/app/commits/{sha}/checks")),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    let body = res.text().await.unwrap();
    assert!(
        !body.contains("cloudflare")
            && !body.contains("vercel")
            && !body.contains("dash.cloudflare"),
        "private check details leaked: {body}"
    );

    let res = f
        .server
        .http()
        .get(
            f.server
                .url(&format!("/api/v1/repos/anna/app/commits/{sha}")),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    let body = res.text().await.unwrap();
    assert!(
        !body.contains("Cloudflare") && !body.contains("vercel.example"),
        "private commit leaked checks: {body}"
    );
}

#[tokio::test]
async fn github_api_errors_do_not_stop_lorx_ci() {
    let f = fixture().await;
    link(&f).await;
    f.app.fail_external_reads(true);
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "fail\n")],
    );
    let res = post_webhook(
        &f.server,
        "push",
        "del-fail-ext",
        &push_payload(&sha),
        WEBHOOK_SECRET,
    )
    .await;
    assert_eq!(res.status(), 202);
    let runs = wait_runs(&f).await;
    assert_eq!(runs["items"][0]["workflow"], "ci");
    assert_eq!(runs["items"][0]["commit"], sha);

    let res = f
        .anna
        .get(&format!("/api/v1/repos/anna/app/commits/{sha}/checks"))
        .await;
    assert_eq!(
        res.status(),
        200,
        "{}",
        res.text().await.unwrap_or_default()
    );
    let report: Value = res.json().await.unwrap();
    assert_eq!(report["checks"].as_array().unwrap().len(), 0);
    assert_eq!(report["deployments"].as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn linear_issue_keys_in_a_change_request_become_links() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    assert_eq!(
        anna.post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "public", "init_readme": true }),
        )
        .await
        .status(),
        201
    );
    let token = anna
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write", "change_requests": "write" } }),
        )
        .await
        .json::<Value>()
        .await
        .unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{token}@"), 1)
        + "/anna/app.git";
    let work_dir = server.scratch().join("work");
    lorx_testkit::Git::new(server.scratch()).run(&["clone", "-q", &url, "work"]);
    let work = lorx_testkit::Git::new(&work_dir);
    work.run(&["switch", "-qc", "hal-1234-preview"]);
    std::fs::write(work.dir().join("change.txt"), b"change\n").unwrap();
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", "change"]);
    work.run(&["push", "-q", "origin", "hal-1234-preview"]);

    let created = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({
                "head": "hal-1234-preview",
                "title": "HAL-1234 show preview",
                "body": "Fixes HAL-99. Not SHA-256, UTF-8, ISO-8601 or HTTP-404.",
            }),
        )
        .await;
    assert_eq!(
        created.status(),
        201,
        "{}",
        created.text().await.unwrap_or_default()
    );
    let cr: Value = anna
        .get("/api/v1/repos/anna/app/crs/1")
        .await
        .json()
        .await
        .unwrap();
    let keys: Vec<&str> = cr["linear_issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&"HAL-1234"), "{keys:?}");
    assert!(keys.contains(&"HAL-99"), "{keys:?}");
    assert!(!keys.iter().any(|k| k.starts_with("SHA-")), "{keys:?}");
    assert!(!keys.iter().any(|k| k.starts_with("UTF-")), "{keys:?}");
    assert!(!keys.iter().any(|k| k.starts_with("ISO-")), "{keys:?}");
    assert!(!keys.iter().any(|k| k.starts_with("HTTP-")), "{keys:?}");
    let first = cr["linear_issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"] == "HAL-1234")
        .unwrap();
    assert_eq!(first["url"], "https://linear.app/issue/HAL-1234");
}

#[tokio::test]
async fn a_github_pull_request_links_linear_issues_from_title_body_and_branch() {
    let f = fixture().await;
    link(&f).await;
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", CI), ("README.md", "pr\n")],
    );
    let body = json!({
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "title": "HAL-42 preview",
            "body": "See HAL-7. Ignore SHA-256.",
            "head": {
                "sha": sha,
                "ref": "hal-42-preview",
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
    assert_eq!(
        post_webhook(
            &f.server,
            "pull_request",
            "del-pr-lin",
            &body,
            WEBHOOK_SECRET
        )
        .await
        .status(),
        202
    );
    let runs = wait_runs(&f).await;
    let number = runs["items"][0]["number"].as_i64().unwrap();
    let mut run = Value::Null;
    for _ in 0..80 {
        run = f
            .anna
            .get(&format!("/api/v1/repos/anna/app/runs/{number}"))
            .await
            .json()
            .await
            .unwrap();
        if run["linear_issues"]
            .as_array()
            .is_some_and(|a| a.iter().any(|i| i["key"] == "HAL-42"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let keys: Vec<&str> = run["linear_issues"]
        .as_array()
        .unwrap_or_else(|| panic!("no linear_issues on run: {run}"))
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&"HAL-42"), "{keys:?}");
    assert!(keys.contains(&"HAL-7"), "{keys:?}");
    assert!(!keys.contains(&"SHA-256"), "{keys:?}");
}
