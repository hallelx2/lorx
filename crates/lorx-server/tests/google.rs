//! Sign in with Google, against a stand-in Google that checks client credentials, single-use
//! codes, PKCE and the ID token nonce. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{GoogleUser, MockGitHub, MockGoogle, TEST_PASSWORD, TestServer, github, google};
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};

async fn server_with(
    g: &MockGoogle,
    f: impl FnOnce(&mut lorx_server::Config) + Send + 'static,
) -> TestServer {
    let oauth_base = g.base_url();
    let token_url = g.token_url();
    let jwks_url = g.jwks_url();
    let issuer = g.issuer();
    TestServer::builder()
        .configure(move |c| {
            c.google = Some(lorx_server::config::GoogleConfig {
                client_id: google::CLIENT_ID.into(),
                client_secret: google::CLIENT_SECRET.into(),
                issuer,
                oauth_base,
                token_url,
                jwks_url,
            });
            f(c);
        })
        .start()
        .await
}

fn person(sub: &str, email: &str) -> GoogleUser {
    GoogleUser {
        sub: sub.into(),
        email: email.into(),
        email_verified: true,
        name: format!("{email} person"),
    }
}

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

async fn through_google(server: &TestServer, b: &reqwest::Client, query: &str) -> (String, String) {
    let res = b
        .get(server.url(&format!("/api/v1/auth/google/start{query}")))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_redirection(), "start: {}", res.status());
    let to_google = location(&res);
    assert!(to_google.contains("code_challenge="), "{to_google}");
    assert!(to_google.contains("nonce="), "{to_google}");
    let redirect = reqwest::Url::parse(&to_google)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "redirect_uri")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    assert_eq!(
        redirect,
        format!("{}/api/v1/auth/google/callback", server.base_url()),
        "{to_google}"
    );
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(&to_google)
        .send()
        .await
        .unwrap();
    let callback = location(&res);
    assert!(
        callback.contains("/api/v1/auth/google/callback"),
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
    b.post(server.url("/api/v1/auth/google/complete"))
        .header("x-csrf-token", t)
        .json(&json!({ "token": token, "username": username }))
        .send()
        .await
        .unwrap()
}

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
async fn a_new_person_signs_up_with_google_and_signs_in_without_a_password() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    g.sign_in_as(person("sub-42", "octo@example.com"));
    let b = browser();
    let (landing, _) = through_google(&server, &b, "").await;
    assert_eq!(path(&landing), "/register");
    assert_eq!(fragment(&landing).as_deref(), Some("create"));
    assert_eq!(param(&landing, "username").as_deref(), Some("octo"));
    let token = param(&landing, "google_token").unwrap();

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
    assert_eq!(me["identities"], json!(["google"]));
    assert_eq!(complete(&server, &b, &token, "octo2").await.status(), 400);

    let other = browser();
    let (landing, _) = through_google(&server, &other, "?return_to=/anna/app").await;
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
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    let anna = server.sign_up("anna").await;
    g.sign_in_as(person("sub-7", "anna@lorx.test"));

    let stranger = browser();
    let (landing, _) = through_google(&server, &stranger, "").await;
    assert_eq!(
        param(&landing, "error").as_deref(),
        Some("google_email_exists")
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
        through_google(&server, &annas, "?intent=link&return_to=/settings/account").await;
    assert_eq!(path(&landing), "/settings/account");
    assert_eq!(param(&landing, "linked").as_deref(), Some("google"));
    let other = browser();
    through_google(&server, &other, "").await;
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
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    g.sign_in_as(person("sub-9", "nine@example.com"));
    let b = browser();
    let (_, callback) = through_google(&server, &b, "").await;
    let res = b.get(&callback).send().await.unwrap();
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("google_state")
    );

    let victim = browser();
    victim
        .get(server.url("/api/v1/auth/google/start"))
        .send()
        .await
        .unwrap();
    let attacker = browser();
    let res = attacker
        .get(server.url("/api/v1/auth/google/start"))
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
        Some("google_state")
    );
}

#[tokio::test]
async fn an_unverified_email_or_a_wrong_nonce_is_refused() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    g.sign_in_as(GoogleUser {
        sub: "sub-unverified".into(),
        email: "unverified@example.com".into(),
        email_verified: false,
        name: "Unverified".into(),
    });
    let (landing, _) = through_google(&server, &browser(), "").await;
    assert_eq!(
        param(&landing, "error").as_deref(),
        Some("google_no_verified_email")
    );

    g.sign_in_as(person("sub-nonce", "nonce@example.com"));
    g.send_wrong_nonce();
    let (landing, _) = through_google(&server, &browser(), "").await;
    assert_eq!(param(&landing, "error").as_deref(), Some("google_failed"));
}

#[tokio::test]
async fn without_configuration_there_is_no_google_button() {
    let server = TestServer::start().await;
    let providers: Value = server
        .web()
        .get("/api/v1/auth/providers")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(providers["github"], false);
    assert_eq!(providers["google"], false);
    let res = browser()
        .get(server.url("/api/v1/auth/google/start"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn the_last_way_to_sign_in_cannot_be_unlinked() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    g.sign_in_as(person("sub-12", "twelve@example.com"));
    let b = browser();
    let (landing, _) = through_google(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "google_token").unwrap(),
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

    let annas_browser = server.sign_up("anna").await;
    g.sign_in_as(person("sub-99", "anna-google@example.com"));
    let b = signed_in(&server, "anna").await;
    let (landing, _) =
        through_google(&server, &b, "?intent=link&return_to=/settings/account").await;
    assert_eq!(param(&landing, "linked").as_deref(), Some("google"));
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

#[tokio::test]
async fn a_google_only_account_steps_up_through_google() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |c| c.auth.step_up_grace_secs = 0).await;
    g.sign_in_as(person("sub-13", "thirteen@example.com"));
    let b = browser();
    let (landing, _) = through_google(&server, &b, "").await;
    complete(
        &server,
        &b,
        &param(&landing, "google_token").unwrap(),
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
    let (landing, _) = through_google(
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
async fn linking_needs_step_up() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |c| c.auth.step_up_grace_secs = 0).await;
    server.sign_up("anna").await;
    g.sign_in_as(person("sub-21", "someone@example.com"));
    let b = signed_in(&server, "anna").await;
    let res = b
        .get(server.url("/api/v1/auth/google/start?intent=link"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 403);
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
    let (landing, _) = through_google(
        &server,
        &b,
        &format!("?intent=link&return_to=/settings/account&step_up={id}"),
    )
    .await;
    assert_eq!(param(&landing, "linked").as_deref(), Some("google"));
}

#[tokio::test]
async fn a_github_token_cannot_finish_a_google_sign_up() {
    let g = MockGoogle::start().await;
    let gh = MockGitHub::start().await;
    let github_base = gh.base_url();
    let server = server_with(&g, move |c| {
        c.github = Some(lorx_server::config::GitHubConfig {
            client_id: github::CLIENT_ID.into(),
            client_secret: github::CLIENT_SECRET.into(),
            oauth_base: github_base.clone(),
            api_base: github_base,
        });
    })
    .await;
    g.sign_in_as(person("sub-x", "cross@example.com"));
    let b = browser();
    let (landing, _) = through_google(&server, &b, "").await;
    let token = param(&landing, "google_token").unwrap();
    let t = csrf(&server, &b).await;
    let res = b
        .post(server.url("/api/v1/auth/github/complete"))
        .header("x-csrf-token", t)
        .json(&json!({ "token": token, "username": "cross" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "invalid_token");
}

#[tokio::test]
async fn providers_reports_google_when_configured() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |_| {}).await;
    let providers: Value = server
        .web()
        .get("/api/v1/auth/providers")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(providers["google"], true);
    assert_eq!(providers["github"], false);
}

#[tokio::test]
async fn the_callback_returns_to_the_web_origin() {
    let g = MockGoogle::start().await;
    let server = server_with(&g, |c| {
        c.web_url = Some("https://lorx.example".into());
    })
    .await;
    let res = browser()
        .get(server.url("/api/v1/auth/google/start"))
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
    assert_eq!(redirect, "https://lorx.example/api/v1/auth/google/callback");
}
