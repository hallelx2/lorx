//! HAL-1479: sign in with GitHub, against a stand-in GitHub that checks client credentials,
//! single-use codes and PKCE. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{GitHubUser, MockGitHub, TEST_PASSWORD, TestServer, github};
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};

async fn server_with(
    gh: &MockGitHub,
    f: impl FnOnce(&mut lorx_server::Config) + Send + 'static,
) -> TestServer {
    let base = gh.base_url();
    TestServer::builder()
        .configure(move |c| {
            c.github = Some(lorx_server::config::GitHubConfig {
                client_id: github::CLIENT_ID.into(),
                client_secret: github::CLIENT_SECRET.into(),
                oauth_base: base.clone(),
                api_base: base,
            });
            f(c);
        })
        .start()
        .await
}

fn octo(id: u64, login: &str, email: &str) -> GitHubUser {
    GitHubUser {
        id,
        login: login.into(),
        name: format!("{login} person"),
        email: email.into(),
        email_verified: true,
    }
}

/// A browser that keeps cookies but lets the test follow redirects itself.
fn browser() -> reqwest::Client {
    reqwest::Client::builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

fn location(res: &reqwest::Response) -> String {
    res.headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default()
}

/// Goes through "Continue with GitHub" and returns where the browser lands, and the callback URL
/// it passed through (for replay tests).
async fn through_github(server: &TestServer, b: &reqwest::Client, query: &str) -> (String, String) {
    let res = b
        .get(server.url(&format!("/api/v1/auth/github/start{query}")))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_redirection(), "start: {}", res.status());
    let to_github = location(&res);
    let redirect = reqwest::Url::parse(&to_github)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "redirect_uri")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    assert_eq!(
        redirect,
        format!("{}/api/v1/auth/github/callback", server.base_url()),
        "{to_github}"
    );
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(&to_github)
        .send()
        .await
        .unwrap();
    let callback = location(&res);
    assert!(
        callback.contains("/api/v1/auth/github/callback"),
        "{callback}"
    );
    let res = b.get(&callback).send().await.unwrap();
    assert!(res.status().is_redirection(), "callback: {}", res.status());
    (location(&res), callback)
}

fn param(url: &str, key: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

fn fragment(url: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .fragment()
        .map(str::to_owned)
}

fn path(url: &str) -> String {
    reqwest::Url::parse(url).unwrap().path().to_owned()
}

async fn csrf(server: &TestServer, b: &reqwest::Client) -> String {
    let body: Value = b
        .get(server.url("/api/v1/auth/csrf"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    body["token"].as_str().unwrap().to_owned()
}

async fn complete(
    server: &TestServer,
    b: &reqwest::Client,
    token: &str,
    username: &str,
) -> reqwest::Response {
    let t = csrf(server, b).await;
    b.post(server.url("/api/v1/auth/github/complete"))
        .header("x-csrf-token", t)
        .json(&json!({ "token": token, "username": username }))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_new_person_signs_up_with_github_and_signs_in_without_a_password() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    gh.sign_in_as(octo(42, "octo-cat", "octo@example.com"));
    let b = browser();
    let (landing, _) = through_github(&server, &b, "").await;
    assert_eq!(path(&landing), "/register");
    assert_eq!(fragment(&landing).as_deref(), Some("create"));
    assert_eq!(
        param(&landing, "username").as_deref(),
        Some("octo-cat"),
        "GitHub's login is suggested"
    );
    let token = param(&landing, "github_token").unwrap();

    let res = complete(&server, &b, &token, "octo").await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let me: Value = b
        .get(server.url("/api/v1/me"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["username"], "octo");
    assert_eq!(me["email"], "octo@example.com");
    assert_eq!(me["has_password"], false);
    assert_eq!(me["identities"], json!(["github"]));
    assert_eq!(me["plan"], "free", "a GitHub sign-up starts on Free too");
    // The link works once.
    assert_eq!(complete(&server, &b, &token, "octo2").await.status(), 400);

    // Later, in another browser: GitHub alone signs them in.
    let other = browser();
    let (landing, _) = through_github(&server, &other, "?return_to=/anna/app").await;
    assert_eq!(path(&landing), "/anna/app");
    let me: Value = other
        .get(server.url("/api/v1/me"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["username"], "octo");
}

#[tokio::test]
async fn a_matching_email_never_links_without_signing_in() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    let anna = server.sign_up("anna").await;
    gh.sign_in_as(octo(7, "anna-gh", "anna@lorx.test"));

    // Someone with a GitHub account using anna's email gets nothing.
    let stranger = browser();
    let (landing, _) = through_github(&server, &stranger, "").await;
    assert_eq!(
        param(&landing, "error").as_deref(),
        Some("github_email_exists")
    );
    assert_eq!(
        stranger
            .get(server.url("/api/v1/me"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    assert!(
        server
            .state
            .store
            .identities_of(&user.id)
            .await
            .unwrap()
            .is_empty()
    );

    // Anna, signed in, links it from settings; after that GitHub signs her in.
    let annas = browser();
    let t = csrf(&server, &annas).await;
    annas
        .post(server.url("/api/v1/auth/signin"))
        .header("x-csrf-token", t)
        .json(&json!({ "username_or_email": "anna", "password": TEST_PASSWORD }))
        .send()
        .await
        .unwrap();
    let (landing, _) =
        through_github(&server, &annas, "?intent=link&return_to=/settings/account").await;
    assert_eq!(path(&landing), "/settings/account");
    assert_eq!(param(&landing, "linked").as_deref(), Some("github"));
    let other = browser();
    through_github(&server, &other, "").await;
    let me: Value = other
        .get(server.url("/api/v1/me"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["username"], "anna");
    drop(anna);
}

#[tokio::test]
async fn a_replayed_or_foreign_callback_is_refused() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    gh.sign_in_as(octo(9, "nine", "nine@example.com"));
    let b = browser();
    let (_, callback) = through_github(&server, &b, "").await;
    // The same callback again: the state is spent.
    let res = b.get(&callback).send().await.unwrap();
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("github_state")
    );

    // A callback started in one browser, finished in another (login CSRF): refused, even when
    // the victim's browser holds a nonce of its own.
    let victim = browser();
    victim
        .get(server.url("/api/v1/auth/github/start"))
        .send()
        .await
        .unwrap();
    let attacker = browser();
    let res = attacker
        .get(server.url("/api/v1/auth/github/start"))
        .send()
        .await
        .unwrap();
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(location(&res))
        .send()
        .await
        .unwrap();
    let res = victim.get(location(&res)).send().await.unwrap();
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("github_state")
    );
    assert_eq!(
        victim
            .get(server.url("/api/v1/me"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}

#[tokio::test]
async fn return_to_stays_on_this_site() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    gh.sign_in_as(octo(11, "eleven", "eleven@example.com"));
    let b = browser();
    // Sign up first so the next pass signs in and uses return_to.
    let (landing, _) = through_github(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "github_token").unwrap(),
        "eleven",
    )
    .await;
    for evil in [
        "//evil.example/x",
        "https://evil.example",
        "/\\\\evil.example",
    ] {
        let (landing, _) = through_github(
            &server,
            &browser(),
            &format!("?return_to={}", urlencode(evil)),
        )
        .await;
        assert!(
            landing.starts_with(&server.base_url()),
            "{evil} → {landing}"
        );
        assert_eq!(path(&landing), "/dashboard", "{evil}");
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[tokio::test]
async fn the_last_way_to_sign_in_cannot_be_unlinked() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    gh.sign_in_as(octo(12, "twelve", "twelve@example.com"));
    let b = browser();
    let (landing, _) = through_github(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "github_token").unwrap(),
        "twelve",
    )
    .await;
    let list: Value = b
        .get(server.url("/api/v1/user/identities"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let t = csrf(&server, &b).await;
    let res = b
        .delete(server.url(&format!("/api/v1/user/identities/{id}")))
        .header("x-csrf-token", &t)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "last_sign_in_method"
    );

    // An account with a password may unlink GitHub.
    let annas_browser = server.sign_up("anna").await;
    let (landing, _) = link_as_anna(&server, &gh).await;
    assert_eq!(param(&landing, "linked").as_deref(), Some("github"));
    let list: Value = annas_browser
        .get("/api/v1/user/identities")
        .await
        .json()
        .await
        .unwrap();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let res = annas_browser
        .send_with(
            Method::DELETE,
            &format!("/api/v1/user/identities/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(res.status(), 204);
}

/// Signs in as anna in a fresh browser and links a new GitHub user to her account.
async fn link_as_anna(server: &TestServer, gh: &MockGitHub) -> (String, String) {
    gh.sign_in_as(octo(99, "anna-octo", "anna-octo@example.com"));
    let b = browser();
    let t = csrf(server, &b).await;
    b.post(server.url("/api/v1/auth/signin"))
        .header("x-csrf-token", t)
        .json(&json!({ "username_or_email": "anna", "password": TEST_PASSWORD }))
        .send()
        .await
        .unwrap();
    through_github(server, &b, "?intent=link&return_to=/settings/account").await
}

#[tokio::test]
async fn without_configuration_there_is_no_github_button() {
    let server = TestServer::start().await;
    let providers: Value = server
        .web()
        .get("/api/v1/auth/providers")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(providers["github"], false);
    let res = browser()
        .get(server.url("/api/v1/auth/github/start"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn a_github_only_account_steps_up_through_github() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |c| c.auth.step_up_grace_secs = 0).await;
    gh.sign_in_as(octo(13, "thirteen", "thirteen@example.com"));
    let b = browser();
    let (landing, _) = through_github(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "github_token").unwrap(),
        "thirteen",
    )
    .await;
    let t = csrf(&server, &b).await;
    b.post(server.url("/api/v1/repos"))
        .header("x-csrf-token", &t)
        .json(&json!({ "name": "app", "visibility": "private" }))
        .send()
        .await
        .unwrap();
    let res = b
        .delete(server.url("/api/v1/repos/thirteen/app"))
        .header("x-csrf-token", &t)
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "step_up_required"
    );
    // No password to re-enter...
    let res = b
        .post(server.url("/api/v1/auth/step-up"))
        .header("x-csrf-token", &t)
        .json(&json!({ "password": "x" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "no_password"
    );
    // ...so GitHub confirms it's them.
    let (landing, _) = through_github(
        &server,
        &b,
        "?intent=step_up&return_to=/thirteen/app/settings",
    )
    .await;
    let step = param(&landing, "step_up").expect("a step-up id");
    let res = b
        .delete(server.url("/api/v1/repos/thirteen/app"))
        .header("x-csrf-token", &t)
        .header("x-lorx-step-up", step)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
}

#[tokio::test]
async fn the_confirmation_is_bound_to_the_browser_and_checks_the_username() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    server.sign_up("octo").await;
    gh.sign_in_as(octo(14, "octo", "someone@example.com"));
    let b = browser();
    let (landing, _) = through_github(&server, &b, "").await;
    assert_eq!(
        param(&landing, "username").as_deref(),
        Some("octo-1"),
        "a taken login gets a free variant"
    );
    let token = param(&landing, "github_token").unwrap();
    assert_eq!(
        complete(&server, &browser(), &token, "someone")
            .await
            .status(),
        400,
        "another browser cannot use the link"
    );
    let res = complete(&server, &b, &token, "octo").await;
    assert_eq!(res.status(), 422, "taken");
    assert_eq!(complete(&server, &b, &token, "-bad-").await.status(), 422);
    assert_eq!(complete(&server, &b, &token, "octo-1").await.status(), 200);
}

// ---- the review's findings --------------------------------------------------------------

/// Signs in with a password in a fresh browser.
async fn signed_in(server: &TestServer, username: &str) -> reqwest::Client {
    let b = browser();
    let t = csrf(server, &b).await;
    let res = b
        .post(server.url("/api/v1/auth/signin"))
        .header("x-csrf-token", t)
        .json(&json!({ "username_or_email": username, "password": TEST_PASSWORD }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    b
}

#[tokio::test]
async fn linking_needs_step_up() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |c| c.auth.step_up_grace_secs = 0).await;
    server.sign_up("anna").await;
    gh.sign_in_as(octo(21, "someone", "someone@example.com"));
    let b = signed_in(&server, "anna").await;
    let res = b
        .get(server.url("/api/v1/auth/github/start?intent=link"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        403,
        "a stolen session cannot add a lasting way in"
    );
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "step_up_required"
    );

    let t = csrf(&server, &b).await;
    let step: Value = b
        .post(server.url("/api/v1/auth/step-up"))
        .header("x-csrf-token", t)
        .json(&json!({ "password": TEST_PASSWORD }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = step["step_up_id"].as_str().unwrap();
    let (landing, _) = through_github(
        &server,
        &b,
        &format!("?intent=link&return_to=/settings/account&step_up={id}"),
    )
    .await;
    assert_eq!(param(&landing, "linked").as_deref(), Some("github"));
    let notice = server
        .mail
        .wait_for("anna@lorx.test", std::time::Duration::from_secs(3), |m| {
            m.subject.contains("was linked")
        })
        .await;
    assert!(notice.is_some(), "the owner is told");
}

#[tokio::test]
async fn a_link_started_before_signing_out_does_not_complete() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    server.sign_up("anna").await;
    gh.sign_in_as(octo(22, "late", "late@example.com"));
    let b = signed_in(&server, "anna").await;
    let res = b
        .get(server.url("/api/v1/auth/github/start?intent=link&return_to=/settings/account"))
        .send()
        .await
        .unwrap();
    let to_github = location(&res);
    // Signs out before GitHub answers.
    let t = csrf(&server, &b).await;
    b.post(server.url("/api/v1/auth/signout"))
        .header("x-csrf-token", t)
        .send()
        .await
        .unwrap();
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(&to_github)
        .send()
        .await
        .unwrap();
    let res = b.get(location(&res)).send().await.unwrap();
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("github_session_changed")
    );
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    assert!(
        server
            .state
            .store
            .identities_of(&user.id)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn disabled_accounts_and_closed_sign_up_are_respected() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    gh.sign_in_as(octo(23, "gone", "gone@example.com"));
    let b = browser();
    let (landing, _) = through_github(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "github_token").unwrap(),
        "gone",
    )
    .await;
    let user = server
        .state
        .store
        .user_by_username("gone")
        .await
        .unwrap()
        .unwrap();
    server
        .state
        .store
        .set_user_disabled(&user.id, true)
        .await
        .unwrap();
    let (landing, _) = through_github(&server, &browser(), "").await;
    assert_eq!(
        param(&landing, "error").as_deref(),
        Some("account_disabled")
    );

    let closed = server_with(&gh, |c| c.auth.signup_open = false).await;
    gh.sign_in_as(octo(24, "new", "new@example.com"));
    let (landing, _) = through_github(&closed, &browser(), "").await;
    assert_eq!(param(&landing, "error").as_deref(), Some("signup_closed"));
}

#[tokio::test]
async fn parameters_go_before_a_fragment() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    server.sign_up("anna").await;
    gh.sign_in_as(octo(25, "frag", "frag@example.com"));
    let b = signed_in(&server, "anna").await;
    let (landing, _) = through_github(
        &server,
        &b,
        &format!(
            "?intent=link&return_to={}",
            "%2Fsettings%2Faccount%3Ftab%3D1%23identities"
        ),
    )
    .await;
    assert_eq!(path(&landing), "/settings/account");
    assert_eq!(param(&landing, "tab").as_deref(), Some("1"));
    assert_eq!(param(&landing, "linked").as_deref(), Some("github"));
    assert_eq!(fragment(&landing).as_deref(), Some("identities"));
}

#[tokio::test]
async fn accounts_with_a_password_step_up_with_it() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    server.sign_up("anna").await;
    let b = signed_in(&server, "anna").await;
    let res = b
        .get(server.url("/api/v1/auth/github/start?intent=step_up"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 409);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "use_password"
    );
}

#[tokio::test]
async fn every_way_out_is_audited() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |_| {}).await;
    server.sign_up("anna").await;
    // Looking up providers is not an auth event.
    let res = server.web().get("/api/v1/auth/providers").await;
    let id = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    assert!(
        server
            .state
            .store
            .audit_by_request(&id)
            .await
            .unwrap()
            .is_empty()
    );
    // A matching email: refused, and recorded with its reason.
    gh.sign_in_as(octo(26, "clash", "anna@lorx.test"));
    let b = browser();
    let (_, callback) = through_github(&server, &b, "").await;
    let res = b.get(&callback).send().await.unwrap();
    let id = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let events = server.state.store.audit_by_request(&id).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, "auth.github_failed");
    assert_eq!(
        events[0].details["reason"], "github_state",
        "the replayed callback is refused and recorded"
    );
}

#[tokio::test]
async fn the_callback_returns_to_the_web_origin() {
    let gh = MockGitHub::start().await;
    let server = server_with(&gh, |c| {
        c.web_url = Some("https://lorx.example".into());
    })
    .await;
    let res = browser()
        .get(server.url("/api/v1/auth/github/start"))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_redirection(), "start: {}", res.status());
    let redirect = reqwest::Url::parse(&location(&res))
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "redirect_uri")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    assert_eq!(redirect, "https://lorx.example/api/v1/auth/github/callback");
}
