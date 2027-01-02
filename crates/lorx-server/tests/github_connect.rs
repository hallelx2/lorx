//! Connecting GitHub from Lorx: the install round trip, who is shown an installation, running
//! a repository on Lorx, and what happens when GitHub takes the access away. Runs on SQLite,
//! and on Postgres when LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_testkit::{
    APP_ID, INSTALLATION_ID, MockGitHubApp, TestServer, WEBHOOK_SECRET, WebClient, github_user_id,
    require_git,
};
use reqwest::Method;
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    app: MockGitHubApp,
}

async fn fixture() -> Fixture {
    fixture_with(30_000).await
}

async fn fixture_with(request_timeout_ms: u64) -> Fixture {
    require_git();
    let app = MockGitHubApp::start().await;
    let out = std::process::Command::new("openssl")
        .args(["genrsa", "2048"])
        .output()
        .expect("openssl genrsa");
    let key = String::from_utf8(out.stdout).unwrap();
    let (api, git) = (app.api_base(), app.git_base());
    let server = TestServer::builder()
        .configure(move |c| {
            c.request_timeout_ms = request_timeout_ms;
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
    link_github(&server, "anna").await;
    app.put_repo("acme", "app", &[("README.md", "hi\n")]);
    Fixture { server, anna, app }
}

/// Links a GitHub account with the same login.
async fn link_github(server: &TestServer, username: &str) {
    let store = &server.state.store;
    let user = store.user_by_username(username).await.unwrap().unwrap();
    store
        .link_identity(
            &user.id,
            "github",
            &lorx_db::ProviderProfile {
                provider_user_id: github_user_id(username).to_string(),
                login: username.to_owned(),
                name: username.to_owned(),
                verified_email: None,
            },
        )
        .await
        .unwrap();
}

/// Presses Connect GitHub and returns the `state` GitHub is given.
async fn begin(who: &WebClient) -> String {
    let res = who.get("/api/v1/github/connect/start").await;
    let to = res.headers()["location"].to_str().unwrap().to_owned();
    let url = reqwest::Url::parse(&to).unwrap();
    assert!(
        to.starts_with("https://github.example/apps/lorx-test/installations/new?"),
        "{to}"
    );
    url.query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned()
}

/// Comes back from GitHub. Returns the query of the Lorx page the browser lands on.
async fn come_back(who: &WebClient, state: &str, installation: &str) -> String {
    let res = who
        .get(&format!(
            "/api/v1/github/connect/callback?state={state}&installation_id={installation}&setup_action=install"
        ))
        .await;
    assert_eq!(res.url().path(), "/settings/integrations/github");
    res.url().query().unwrap_or("").to_owned()
}

async fn connect(who: &WebClient, installation: i64) -> String {
    let state = begin(who).await;
    come_back(who, &state, &installation.to_string()).await
}

async fn body(res: reqwest::Response, status: u16) -> Value {
    let got = res.status().as_u16();
    let text = res.text().await.unwrap();
    assert_eq!(got, status, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn installations(who: &WebClient) -> Value {
    body(who.get("/api/v1/github/installations").await, 200).await
}

async fn repos(who: &WebClient, installation: i64, page: u32) -> reqwest::Response {
    who.get(&format!(
        "/api/v1/github/installations/{installation}/repos?page={page}"
    ))
    .await
}

fn wanted(name: &str) -> Value {
    json!({ "installation_id": INSTALLATION_ID, "owner": "acme", "name": name })
}

async fn run_on_lorx(who: &WebClient, req: Value) -> reqwest::Response {
    who.post("/api/v1/github/repos", req).await
}

async fn webhook(f: &Fixture, event: &str, delivery: &str, payload: &Value) {
    let bytes = serde_json::to_vec(payload).unwrap();
    let res = reqwest::Client::new()
        .post(f.server.url("/api/v1/github/app/webhook"))
        .header("x-github-event", event)
        .header("x-github-delivery", delivery)
        .header(
            "x-hub-signature-256",
            lorx_server::github_app::sign_body(WEBHOOK_SECRET, &bytes),
        )
        .body(bytes)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    for _ in 0..100 {
        let d = f.server.state.store.github_delivery(delivery).await;
        if d.unwrap().unwrap().status == "done" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("delivery {delivery} was not handled");
}

fn about(installation: i64, action: &str) -> Value {
    json!({ "action": action, "installation": { "id": installation } })
}

async fn access_lost(f: &Fixture) -> bool {
    let link = body(f.anna.get("/api/v1/repos/anna/app/github").await, 200).await;
    assert_eq!(link["enabled"], true, "the owner's own switch is untouched");
    !link["access_lost_at"].is_null()
}

async fn run_count(f: &Fixture) -> usize {
    let v = body(f.anna.get("/api/v1/repos/anna/app/runs").await, 200).await;
    v["items"].as_array().unwrap().len()
}

async fn post_push(base: &str, delivery: &str, payload: &Value) {
    let bytes = serde_json::to_vec(payload).unwrap();
    let res = reqwest::Client::new()
        .post(format!("{base}/api/v1/github/app/webhook"))
        .header("x-github-event", "push")
        .header("x-github-delivery", delivery)
        .header(
            "x-hub-signature-256",
            lorx_server::github_app::sign_body(WEBHOOK_SECRET, &bytes),
        )
        .body(bytes)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

fn push(sha: &str) -> Value {
    json!({
        "ref": "refs/heads/main",
        "after": sha,
        "deleted": false,
        "repository": { "name": "app", "owner": { "login": "acme" } },
        "installation": { "id": INSTALLATION_ID },
    })
}

/// Reproduction for #166: a public GitHub repository is created private on Lorx, so a
/// signed-out visitor gets 404.
#[tokio::test]
async fn a_public_github_repository_is_visible_signed_out() {
    let f = fixture().await;
    f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", "lint: echo lint\n")],
    );
    f.app.set_repo_private("acme", "app", false);
    let landed = connect(&f.anna, INSTALLATION_ID).await;
    assert_eq!(landed, format!("installation={INSTALLATION_ID}"));
    let made = body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    assert_eq!(made["created"], true);
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        200,
        "signed-out read of a public GitHub repository: {}",
        res.text().await.unwrap_or_default()
    );

    // A private GitHub repository stays hidden.
    f.app.put_repo("acme", "secret", &[("README.md", "no\n")]);
    let made = body(run_on_lorx(&f.anna, wanted("secret")).await, 200).await;
    assert_eq!(made["created"], true);
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/secret"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);

    let sha = f.app.put_repo(
        "acme",
        "app",
        &[(".lorx/actions/ci.yml", "lint: echo lint\n")],
    );
    webhook(&f, "push", "public-run", &push(&sha)).await;
    let mut number = None;
    for _ in 0..80 {
        let runs = body(f.anna.get("/api/v1/repos/anna/app/runs").await, 200).await;
        if let Some(n) = runs["items"][0]["number"].as_i64() {
            number = Some(n);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let number = number.expect("a run for the public repository");
    let res = reqwest::Client::new()
        .get(
            f.server
                .url(&format!("/api/v1/repos/anna/app/runs/{number}")),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200, "signed-out run read");

    // Made private on GitHub: the next push hides it from signed-out visitors.
    f.app.set_repo_private("acme", "app", true);
    let sha = f.app.put_repo(
        "acme",
        "app",
        &[
            (".lorx/actions/ci.yml", "lint: echo lint\n"),
            ("README.md", "now private\n"),
        ],
    );
    webhook(&f, "push", "made-private", &push(&sha)).await;
    let mut hidden = false;
    for _ in 0..80 {
        let res = reqwest::Client::new()
            .get(f.server.url("/api/v1/repos/anna/app"))
            .send()
            .await
            .unwrap();
        if res.status() == 404 {
            hidden = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(hidden, "a repository made private on GitHub stayed public");
}

/// A visibility lookup that fails while linking must not leave the repository public.
#[tokio::test]
async fn a_failed_visibility_lookup_while_linking_makes_the_repository_private() {
    let f = fixture().await;
    f.app.put_repo("acme", "app", &[("README.md", "public\n")]);
    f.app.set_repo_private("acme", "app", false);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);

    f.app.set_down(true);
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
    assert_ne!(res.status(), 200, "a failed lookup must not report success");
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        404,
        "a repository whose visibility could not be confirmed stayed public"
    );
}

/// A public row whose private write did not land stays hidden from signed-out visitors.
#[tokio::test]
async fn an_unconfirmed_visibility_write_hides_a_public_repository() {
    let f = fixture().await;
    f.app.put_repo("acme", "app", &[("README.md", "public\n")]);
    f.app.set_repo_private("acme", "app", false);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(repo.visibility, lorx_core::Visibility::Public);
    f.server.state.hold_visibility_unconfirmed(&repo.id);
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        404,
        "an unconfirmed public repository stayed readable"
    );
}

/// A private write that fails still hides the public repository from signed-out visitors.
#[tokio::test]
async fn a_failed_private_write_hides_a_public_repository() {
    let f = fixture().await;
    f.app.put_repo("acme", "app", &[("README.md", "public\n")]);
    f.app.set_repo_private("acme", "app", false);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    f.server.state.fail_next_visibility_write();
    f.app.set_down(true);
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
    assert_ne!(
        res.status(),
        200,
        "a failed private write must not report success"
    );
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(repo.visibility, lorx_core::Visibility::Public);
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        404,
        "a failed private write left the public repository readable"
    );
}

/// A rejected link must not leave the existing public repository hidden.
#[tokio::test]
async fn a_failed_link_restores_a_public_repository() {
    let f = fixture().await;
    f.app.put_repo("acme", "other", &[("README.md", "other\n")]);
    f.app.set_repo_private("acme", "other", false);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("other")).await, 200).await;

    let bob = f.server.sign_up("bob").await;
    link_github(&f.server, "bob").await;
    connect(&bob, INSTALLATION_ID).await;
    let mine = json!({ "name": "mine", "visibility": "public" });
    body(bob.post("/api/v1/repos", mine).await, 201).await;
    let mut into = wanted("other");
    into["into"] = json!("mine");
    let res = body(run_on_lorx(&bob, into).await, 409).await;
    assert_eq!(res["error"]["code"], "github_repo_taken");
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/bob/mine"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        200,
        "a rejected link left the public repository hidden"
    );
}

/// An older public lookup must not overwrite a newer private one.
#[tokio::test]
async fn an_older_visibility_lookup_does_not_reopen_a_private_repository() {
    let f = fixture().await;
    f.app.put_repo("acme", "app", &[("README.md", "race\n")]);
    f.app.set_repo_private("acme", "app", false);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;

    f.app.hold_repo_lookup();
    let sha = f.app.put_repo("acme", "app", &[("README.md", "held\n")]);
    let server_url = f.server.base_url();
    let body_json = push(&sha);
    let stale = tokio::spawn({
        let body_json = body_json.clone();
        async move {
            post_push(&server_url, "held-public", &body_json).await;
        }
    });
    f.app.wait_repo_lookup().await;
    f.app.set_repo_private("acme", "app", true);
    // A link request is independent of the delivery worker, so it can overlap the held lookup.
    let anna = f.anna.clone();
    let fresh = tokio::spawn(async move {
        anna.send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/github",
            Some(json!({
                "owner": "acme",
                "name": "app",
                "installation_id": INSTALLATION_ID,
            })),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    f.app.release_repo_lookup();
    let _ = stale.await;
    let fresh = fresh.await.unwrap();
    assert_eq!(
        fresh.status(),
        200,
        "{}",
        fresh.text().await.unwrap_or_default()
    );
    let mut handled = false;
    for _ in 0..100 {
        if f.server
            .state
            .store
            .github_delivery("held-public")
            .await
            .unwrap()
            .is_some_and(|d| d.status == "done" || d.status == "failed" || d.status == "exhausted")
        {
            handled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(handled, "the held visibility lookup never finished");
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/repos/anna/app"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        404,
        "an older public lookup reopened a private repository"
    );
}

#[tokio::test]
async fn connecting_shows_the_repositories_and_one_press_runs_one() {
    let f = fixture().await;
    let before = installations(&f.anna).await;
    assert_eq!(before["github_login"], "anna");
    assert_eq!(before["items"], json!([]));

    let landed = connect(&f.anna, INSTALLATION_ID).await;
    assert_eq!(landed, format!("installation={INSTALLATION_ID}"));
    let after = installations(&f.anna).await;
    assert_eq!(after["items"][0]["account"], "acme");
    let list = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"][0]["full_name"], "acme/app");
    assert_eq!(list["items"][0]["lorx_repo"], Value::Null);
    assert_eq!(list["next_page"], Value::Null);

    // Anna has no Lorx repository: one is made, matching GitHub. This mock repo is private.
    let made = body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    assert_eq!(made["repo"], "anna/app");
    assert_eq!(made["created"], true);
    let repo = body(f.anna.get("/api/v1/repos/anna/app").await, 200).await;
    assert_eq!(repo["visibility"], "private");

    // Again is the same answer, not a second repository.
    let again = body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    assert_eq!(again["repo"], "anna/app");
    assert_eq!(again["created"], false);
    let list = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"][0]["lorx_repo"], "anna/app");

    // And a push there runs here.
    let ci = [(".lorx/actions/ci.yml", "lint: echo lint\n")];
    let sha = f.app.put_repo("acme", "app", &ci);
    webhook(&f, "push", "push-1", &push(&sha)).await;
    assert_eq!(run_count(&f).await, 1);
}

#[tokio::test]
async fn a_forged_installation_id_shows_nothing() {
    let f = fixture().await;
    // Someone else's installation, on an account anna has no part in.
    f.app.install(500, "victim", "User", None);
    f.app.put_repo("victim", "secret-plans", &[("a", "a")]);
    f.app
        .set_repo_permission("anna", "victim/secret-plans", "none");
    assert_eq!(connect(&f.anna, 500).await, "error=github_no_access");
    // The same words as for one that does not exist.
    assert_eq!(connect(&f.anna, 501).await, "error=github_no_access");
    assert_eq!(installations(&f.anna).await["items"], json!([]));
    for id in [500, 501] {
        assert_eq!(repos(&f.anna, id, 1).await.status(), 404);
    }
    for id in [500, INSTALLATION_ID] {
        let req = json!({ "installation_id": id, "owner": "victim", "name": "secret-plans" });
        assert_eq!(run_on_lorx(&f.anna, req).await.status(), 422);
    }
    assert_eq!(
        f.anna.get("/api/v1/repos/anna/secret-plans").await.status(),
        404
    );

    // Reading a repository, or writing to it, is not administering it.
    f.app
        .set_repo_permission("anna", "victim/secret-plans", "write");
    assert_eq!(connect(&f.anna, 500).await, "error=github_no_access");
}

#[tokio::test]
async fn a_state_works_once_and_only_in_the_session_that_started_it() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    link_github(&f.server, "bob").await;
    let id = INSTALLATION_ID.to_string();

    let state = begin(&f.anna).await;
    begin(&bob).await;
    assert_eq!(come_back(&bob, &state, &id).await, "error=github_state");
    assert_eq!(installations(&bob).await["items"], json!([]));

    let ok = format!("installation={id}");
    assert_eq!(come_back(&f.anna, &state, &id).await, ok);
    assert_eq!(come_back(&f.anna, &state, &id).await, "error=github_state");
    assert_eq!(
        come_back(&f.anna, "made-up", &id).await,
        "error=github_state"
    );

    // Signed out and in again in the same browser: a different session.
    let state = begin(&f.anna).await;
    f.anna.post("/api/v1/auth/signout", json!({})).await;
    assert_eq!(come_back(&f.anna, &state, &id).await, "error=github_state");
    let again = json!({ "username_or_email": "anna", "password": lorx_testkit::TEST_PASSWORD });
    let res = f.anna.post("/api/v1/auth/signin", again.clone()).await;
    assert_eq!(res.status(), 200);
    let state = begin(&f.anna).await;
    f.anna.post("/api/v1/auth/signout", json!({})).await;
    let res = f.anna.post("/api/v1/auth/signin", again).await;
    assert_eq!(res.status(), 200);
    assert_eq!(come_back(&f.anna, &state, &id).await, "error=github_state");
}

#[tokio::test]
async fn the_repository_started_from_survives_the_trip_to_github() {
    let f = fixture().await;
    let res = f.anna.get("/api/v1/github/connect/start?into=my-app").await;
    let to = reqwest::Url::parse(res.headers()["location"].to_str().unwrap()).unwrap();
    let (_, state) = to.query_pairs().find(|(k, _)| k == "state").unwrap();
    assert_eq!(
        come_back(&f.anna, &state, "99").await,
        "installation=99&into=my-app"
    );
}

#[tokio::test]
async fn a_slow_proof_sends_the_person_on_and_still_finishes() {
    let f = fixture_with(5000).await;
    f.app.set_slow(Duration::from_secs(3));
    assert_eq!(connect(&f.anna, INSTALLATION_ID).await, "checking=1");
    for _ in 0..50 {
        if installations(&f.anna).await["items"][0]["account"] == "acme" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the proof was lost");
}

#[tokio::test]
async fn a_token_that_creates_repositories_cannot_relink_one() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    // Told no more than any other request of its kind: one that cannot see it hears 404.
    for (code, status) in [("none", 404), ("write", 403)] {
        let ask = json!({
            "name": "ci", "expires_in_days": 30, "repo_scope": "all_mine",
            "permissions": { "create_repos": true, "code": code },
        });
        let made = body(f.anna.post("/api/v1/user/tokens", ask).await, 201).await;
        let res = reqwest::Client::new()
            .post(f.server.url("/api/v1/github/repos"))
            .bearer_auth(made["secret"].as_str().unwrap())
            .json(&wanted("app"))
            .send()
            .await
            .unwrap();
        body(res, status).await;
    }
}

#[tokio::test]
async fn a_deleted_repository_that_holds_the_link_is_named() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let store = &f.server.state.store;
    let repo = store.repo_by_slug("anna", "app").await.unwrap().unwrap();
    let window = chrono::Duration::days(1);
    store.soft_delete_repo(&repo.id, window).await.unwrap();
    let list = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"][0]["deleted_repo"], "anna/app");
    assert_eq!(list["items"][0]["taken"], true);
    let res = body(run_on_lorx(&f.anna, wanted("app")).await, 409).await;
    let said = res["error"]["message"].as_str().unwrap();
    assert!(said.contains("deleted repository app"), "{said}");
}

#[tokio::test]
async fn one_repository_github_cannot_answer_for_does_not_hold_back_the_rest() {
    let f = fixture().await;
    f.app.put_repo("acme", "other", &[("a", "a")]);
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("other")).await, 200).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let refresh =
        || lorx_server::github_app::refresh_installation(&f.server.state, INSTALLATION_ID);
    f.app.suspend(INSTALLATION_ID, true);
    refresh().await.unwrap();
    assert!(access_lost(&f).await);
    f.app.suspend(INSTALLATION_ID, false);
    f.app.set_broken(Some("acme/other"));
    assert!(refresh().await.is_err(), "the delivery is retried");
    assert!(!access_lost(&f).await);
}

#[tokio::test]
async fn reconnecting_keeps_a_pause() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let mut pause = wanted("app");
    pause["enabled"] = json!(false);
    let path = "/api/v1/repos/anna/app/github";
    body(f.anna.send(Method::PUT, path, Some(pause)).await, 200).await;
    let list = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"][0]["paused"], true);
    let again = body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    assert_eq!(again["link"]["enabled"], false);
}

#[tokio::test]
async fn two_repositories_racing_for_one_cannot_replace_each_other() {
    let f = fixture().await;
    f.app.put_repo("acme", "other", &[("a", "a")]);
    let own = json!({ "name": "ci", "visibility": "private" });
    f.anna.post("/api/v1/repos", own).await;
    let into = |name: &str| {
        let mut w = wanted(name);
        w["into"] = json!("ci");
        w
    };
    let (a, b) = tokio::join!(
        run_on_lorx(&f.anna, into("app")),
        run_on_lorx(&f.anna, into("other"))
    );
    let mut got = [a.status().as_u16(), b.status().as_u16()];
    got.sort_unstable();
    assert_eq!(got, [200, 409]);
    let lost = if a.status() == 409 { a } else { b };
    assert_eq!(body(lost, 409).await["error"]["code"], "already_linked");
}

#[tokio::test]
async fn a_repository_thrown_away_is_never_one_that_was_linked() {
    let f = fixture().await;
    let store = &f.server.state.store;
    for name in ["one", "two"] {
        let own = json!({ "name": name, "visibility": "private" });
        f.anna.post("/api/v1/repos", own).await;
    }
    let link = |repo_id| lorx_db::NewGithubRepoLink {
        repo_id,
        github_owner: "acme",
        github_name: "app",
        installation_id: INSTALLATION_ID,
        enabled: true,
    };
    let one = store.repo_by_slug("anna", "one").await.unwrap().unwrap();
    store.connect_github_repo(link(&one.id)).await.unwrap();
    assert!(!store.discard_unlinked_repo(&one.id).await.unwrap());
    let two = store.repo_by_slug("anna", "two").await.unwrap().unwrap();
    assert!(store.discard_unlinked_repo(&two.id).await.unwrap());
    assert!(matches!(
        store.connect_github_repo(link(&two.id)).await,
        Err(lorx_db::Error::RepoGone)
    ));
}

#[tokio::test]
async fn an_answer_about_a_replaced_link_changes_nothing() {
    let f = fixture().await;
    f.app.put_repo("acme", "other", &[("a", "a")]);
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let store = &f.server.state.store;
    let asked = store.github_link_by_github("acme", "app").await;
    let asked = asked.unwrap().unwrap();
    let path = "/api/v1/repos/anna/app/github";
    let res = f.anna.send(Method::PUT, path, Some(wanted("other"))).await;
    body(res, 200).await;
    assert!(!store.set_github_link_access(&asked, false).await.unwrap());
    assert!(!access_lost(&f).await);
}

#[tokio::test]
async fn removed_installations_do_not_hide_the_one_still_there() {
    let f = fixture().await;
    let store = &f.server.state.store;
    let anna = store.user_by_username("anna").await.unwrap().unwrap();
    connect(&f.anna, INSTALLATION_ID).await;
    for id in 1000..1101 {
        let gone = lorx_db::NewGithubInstallation {
            installation_id: id,
            account_id: id,
            account_login: format!("gone{id}"),
            account_type: "Organization".into(),
            suspended_at: None,
        };
        store.put_github_installation(&gone).await.unwrap();
        store.prove_github_installation(&anna.id, id).await.unwrap();
        store.remove_github_installation(id).await.unwrap();
    }
    let items = installations(&f.anna).await["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 1);
    body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
}

#[tokio::test]
async fn checks_left_open_by_a_suspension_finish_when_it_ends() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let ci = [(".lorx/actions/ci.yml", "lint: echo lint\n")];
    let sha = f.app.put_repo("acme", "app", &ci);
    webhook(&f, "push", "p1", &push(&sha)).await;
    let check = |f: &Fixture| f.app.checks().first().map(|c| c.status.clone());
    for _ in 0..80 {
        if check(&f).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(check(&f).as_deref(), Some("queued"));

    f.app.suspend(INSTALLATION_ID, true);
    webhook(&f, "installation", "i1", &about(INSTALLATION_ID, "suspend")).await;
    let cancel = "/api/v1/repos/anna/app/runs/1/cancel";
    body(f.anna.post(cancel, json!({})).await, 200).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(check(&f).as_deref(), Some("queued"), "GitHub refuses it");

    f.app.suspend(INSTALLATION_ID, false);
    let back = about(INSTALLATION_ID, "unsuspend");
    webhook(&f, "installation", "i2", &back).await;
    assert_eq!(check(&f).as_deref(), Some("completed"));
}

#[tokio::test]
async fn coming_back_without_a_state_ignores_the_id() {
    let f = fixture().await;
    let res = f
        .anna
        .get(&format!(
            "/api/v1/github/connect/callback?installation_id={INSTALLATION_ID}&setup_action=update"
        ))
        .await;
    assert_eq!(res.url().path(), "/settings/integrations/github");
    assert_eq!(res.url().query(), None);
    assert_eq!(installations(&f.anna).await["items"], json!([]));
}

#[tokio::test]
async fn an_installation_on_your_own_account_needs_no_return_trip() {
    let f = fixture().await;
    f.app.install(77, "anna", "User", None);
    f.app.put_repo("anna", "blog", &[("a", "a")]);
    let found = installations(&f.anna).await;
    assert_eq!(found["items"][0]["installation_id"], 77);

    // Someone who took over the login is not the person the account was linked to.
    let bob = f.server.sign_up("bob").await;
    let store = &f.server.state.store;
    let user = store.user_by_username("bob").await.unwrap().unwrap();
    let old = lorx_db::ProviderProfile {
        provider_user_id: "12345".into(),
        login: "anna".into(),
        name: "bob".into(),
        verified_email: None,
    };
    store.link_identity(&user.id, "github", &old).await.unwrap();
    assert_eq!(installations(&bob).await["items"], json!([]));
}

#[tokio::test]
async fn a_login_taken_over_by_someone_else_proves_nothing() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    f.app.reassign_login("anna");
    let list = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"], json!([]));
    assert_eq!(run_on_lorx(&f.anna, wanted("app")).await.status(), 422);
    // The older way of linking checks it too.
    let mine = json!({ "name": "mine", "visibility": "private" });
    f.anna.post("/api/v1/repos", mine).await;
    let res = f
        .anna
        .send(
            Method::PUT,
            "/api/v1/repos/anna/mine/github",
            Some(wanted("app")),
        )
        .await;
    assert_eq!(res.status(), 422);
}

#[tokio::test]
async fn an_account_without_github_is_asked_to_link_it() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    let res = bob.get("/api/v1/github/connect/start").await;
    assert_eq!(res.url().path(), "/settings/integrations/github");
    assert_eq!(res.url().query(), Some("error=github_not_linked"));
    assert_eq!(installations(&bob).await["github_login"], Value::Null);
    let res = body(run_on_lorx(&bob, wanted("app")).await, 409).await;
    assert_eq!(res["error"]["code"], "github_not_linked");
    let nobody = bob.fresh();
    let res = nobody.get("/api/v1/github/connect/start").await;
    assert_eq!(res.status(), 401);
    assert_eq!(
        nobody.get("/api/v1/github/installations").await.status(),
        401
    );
}

#[tokio::test]
async fn an_existing_repository_can_be_used_but_never_silently_repointed() {
    let f = fixture().await;
    f.app.put_repo("acme", "other", &[("a", "a")]);
    let own = json!({ "name": "app", "visibility": "private" });
    f.anna.post("/api/v1/repos", own).await;
    let res = body(run_on_lorx(&f.anna, wanted("app")).await, 409).await;
    assert_eq!(res["error"]["code"], "name_taken");
    let mut into = wanted("app");
    into["into"] = json!("app");
    let used = body(run_on_lorx(&f.anna, into).await, 200).await;
    assert_eq!(used["created"], false);
    let mut other = wanted("other");
    other["into"] = json!("app");
    let res = body(run_on_lorx(&f.anna, other).await, 409).await;
    assert_eq!(res["error"]["code"], "already_linked");

    // A second person who administers it on GitHub cannot take it either.
    let bob = f.server.sign_up("bob").await;
    link_github(&f.server, "bob").await;
    connect(&bob, INSTALLATION_ID).await;
    let res = body(run_on_lorx(&bob, wanted("app")).await, 409).await;
    assert_eq!(res["error"]["code"], "github_repo_taken");
    assert_eq!(bob.get("/api/v1/repos/bob/app").await.status(), 404);
    let list = body(repos(&bob, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(list["items"][0]["taken"], true);
    assert_eq!(list["items"][0]["lorx_repo"], Value::Null, "nor see whose");
}

#[tokio::test]
async fn pressing_twice_at_once_makes_one_repository() {
    let f = fixture().await;
    let (a, b) = tokio::join!(
        run_on_lorx(&f.anna, wanted("app")),
        run_on_lorx(&f.anna, wanted("app"))
    );
    assert!(a.status() == 200 || b.status() == 200);
    for res in [a, b] {
        let status = res.status().as_u16();
        let v: Value = res.json().await.unwrap();
        assert!(
            status == 200 || (status == 409 && v["error"]["code"] == "name_taken"),
            "{v}"
        );
    }
    let list = body(f.anna.get("/api/v1/users/anna/repos").await, 200).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    body(f.anna.get("/api/v1/repos/anna/app/github").await, 200).await;
}

#[tokio::test]
async fn long_lists_are_paged_and_leave_out_what_you_do_not_administer() {
    let f = fixture().await;
    for n in 0..34 {
        // Only what the listing reads: a directory named like a repository.
        f.app.put_empty_repo("acme", &format!("r{n:02}"));
    }
    f.app.set_permission("anna", "read");
    f.app.set_repo_permission("anna", "acme/r33", "admin");
    connect(&f.anna, INSTALLATION_ID).await;
    let first = body(repos(&f.anna, INSTALLATION_ID, 1).await, 200).await;
    assert_eq!(first["items"], json!([]));
    assert_eq!(first["next_page"], 2);
    let second = body(repos(&f.anna, INSTALLATION_ID, 2).await, 200).await;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["name"], "r33");
    assert_eq!(second["next_page"], Value::Null);
}

#[tokio::test]
async fn removing_suspending_and_restoring_the_app_stops_and_resumes_runs() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let ci = [(".lorx/actions/ci.yml", "lint: echo lint\n")];
    let sha = f.app.put_repo("acme", "app", &ci);

    f.app.suspend(INSTALLATION_ID, true);
    webhook(&f, "installation", "i1", &about(INSTALLATION_ID, "suspend")).await;
    assert!(access_lost(&f).await);
    let res = body(repos(&f.anna, INSTALLATION_ID, 1).await, 409).await;
    assert_eq!(res["error"]["code"], "github_suspended");
    webhook(&f, "push", "p1", &push(&sha)).await;
    assert_eq!(run_count(&f).await, 0, "no runs while suspended");

    f.app.suspend(INSTALLATION_ID, false);
    webhook(
        &f,
        "installation",
        "i2",
        &about(INSTALLATION_ID, "unsuspend"),
    )
    .await;
    assert!(!access_lost(&f).await);
    webhook(&f, "push", "p2", &push(&sha)).await;
    assert_eq!(run_count(&f).await, 1);

    // The repository is taken out of the installation, then put back.
    f.app
        .install(INSTALLATION_ID, "acme", "Organization", Some(&[]));
    let event = "installation_repositories";
    webhook(&f, event, "i3", &about(INSTALLATION_ID, "removed")).await;
    assert!(access_lost(&f).await);
    f.app.install(INSTALLATION_ID, "acme", "Organization", None);
    webhook(&f, event, "i4", &about(INSTALLATION_ID, "added")).await;
    assert!(!access_lost(&f).await);

    // An old "suspend" arriving late does not undo what GitHub says now.
    webhook(&f, "installation", "i5", &about(INSTALLATION_ID, "suspend")).await;
    assert!(!access_lost(&f).await);

    // Removed: gone from the list. Installed again it has a new id, and one press reconnects.
    f.app.uninstall(INSTALLATION_ID);
    webhook(&f, "installation", "i6", &about(INSTALLATION_ID, "deleted")).await;
    assert!(access_lost(&f).await);
    assert_eq!(installations(&f.anna).await["items"], json!([]));
    f.app.install(100, "acme", "Organization", None);
    webhook(&f, "installation", "i7", &about(100, "created")).await;
    assert!(
        access_lost(&f).await,
        "a new installation is not trusted by name"
    );
    connect(&f.anna, 100).await;
    let mut again = wanted("app");
    again["installation_id"] = json!(100);
    let back = body(run_on_lorx(&f.anna, again).await, 200).await;
    assert_eq!(back["repo"], "anna/app");
    assert!(!access_lost(&f).await);
}

#[tokio::test]
async fn github_being_down_is_not_mistaken_for_lost_access() {
    let f = fixture().await;
    connect(&f.anna, INSTALLATION_ID).await;
    body(run_on_lorx(&f.anna, wanted("app")).await, 200).await;
    let state = begin(&f.anna).await;
    f.app.set_down(true);
    let landed = come_back(&f.anna, &state, "500").await;
    assert_eq!(landed, "error=github_unreachable");
    let res = body(run_on_lorx(&f.anna, wanted("app")).await, 502).await;
    assert_eq!(res["error"]["code"], "github_unreachable");
    assert!(
        lorx_server::github_app::refresh_installation(&f.server.state, INSTALLATION_ID)
            .await
            .is_err(),
        "the delivery is retried"
    );
    assert!(!access_lost(&f).await);
    let shown = installations(&f.anna).await;
    assert_eq!(shown["items"][0]["account"], "acme", "what is known stays");
}
