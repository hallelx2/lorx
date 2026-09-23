//! HAL-1478 (sign up, verify, sign in and out, reset) and HAL-1482 (audit), end to end against
//! a real server. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::time::{Duration, Instant};

use lorx_testkit::{TestServer, WebClient};
use reqwest::StatusCode;
use serde_json::{Value, json};

const PASSWORD: &str = "a sensible passphrase";

fn code_in(subject: &str) -> String {
    subject
        .split_whitespace()
        .next()
        .filter(|w| w.len() == 6 && w.chars().all(|c| c.is_ascii_digit()))
        .expect("code in subject")
        .to_owned()
}

async fn signup(web: &WebClient, username: &str, email: &str) -> reqwest::Response {
    web.post(
        "/api/v1/auth/signup",
        json!({ "kind": "personal", "name": "Anna Okafor", "username": username, "email": email,
                "password": PASSWORD, "plan": "self", "accept_terms": true }),
    )
    .await
}

async fn latest_code(server: &TestServer, email: &str) -> String {
    let mail = server
        .mail
        .wait_for(email, Duration::from_secs(3), |m| {
            m.subject.contains("is your Lorx code")
        })
        .await
        .expect("code email");
    code_in(&mail.subject)
}

/// Signs up and verifies; returns a signed-in browser.
async fn verified(server: &TestServer, username: &str, email: &str) -> WebClient {
    let web = server.web();
    assert_eq!(signup(&web, username, email).await.status(), 202);
    let code = latest_code(server, email).await;
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": email, "code": code }),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    web
}

async fn error_code(res: reqwest::Response) -> (StatusCode, String) {
    let status = res.status();
    let body: Value = res.json().await.unwrap();
    (
        status,
        body["error"]["code"].as_str().unwrap_or("").to_owned(),
    )
}

async fn audit_actions(server: &TestServer, res_request_id: &str) -> Vec<String> {
    server
        .state
        .store
        .audit_by_request(res_request_id)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect()
}

fn rid(res: &reqwest::Response) -> String {
    res.headers()["x-request-id"].to_str().unwrap().to_owned()
}

fn cookie_names(res: &reqwest::Response) -> Vec<String> {
    let mut names: Vec<String> = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().split('=').next().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

async fn verify(web: &WebClient, email: &str, code: &str) -> reqwest::Response {
    web.post(
        "/api/v1/auth/verify-email",
        json!({ "email": email, "code": code }),
    )
    .await
}

#[tokio::test]
async fn sign_up_verify_and_you_are_signed_in() {
    let server = TestServer::start().await;
    let web = server.web();
    let res = signup(&web, "anna", "anna@lorx.test").await;
    assert_eq!(res.status(), 202);
    let id = rid(&res);
    let body: Value = res.json().await.unwrap();
    assert_eq!(
        body,
        json!({ "pending_verification": true, "email": "anna@lorx.test" })
    );
    assert_eq!(audit_actions(&server, &id).await, ["auth.signup"]);

    // Not signed in yet.
    assert_eq!(web.get("/api/v1/me").await.status(), 401);

    let code = latest_code(&server, "anna@lorx.test").await;
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": code }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let id = rid(&res);
    let me: Value = res.json().await.unwrap();
    assert_eq!(me["username"], "anna");
    assert_eq!(me["email"], "anna@lorx.test");
    assert_eq!(me["emails"][0]["verified"], true);
    assert_eq!(me["has_password"], true);
    assert_eq!(audit_actions(&server, &id).await, ["auth.email_verified"]);

    let me: Value = web.get("/api/v1/me").await.json().await.unwrap();
    assert_eq!(me["username"], "anna");
}

#[tokio::test]
async fn a_wrong_code_fails_and_five_wrong_codes_burn_it() {
    let server = TestServer::start().await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    let code = latest_code(&server, "anna@lorx.test").await;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..5 {
        let res = web
            .post(
                "/api/v1/auth/verify-email",
                json!({ "email": "anna@lorx.test", "code": wrong }),
            )
            .await;
        assert_eq!(
            error_code(res).await,
            (StatusCode::BAD_REQUEST, "invalid_code".into())
        );
    }
    // The right code no longer works: a new one is needed.
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": code }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "code_expired".into())
    );
}

#[tokio::test]
async fn a_new_code_replaces_the_old_one_after_the_cooldown() {
    let server = TestServer::builder()
        .configure(|c| c.auth.resend_cooldown_secs = 0)
        .start()
        .await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    let first = latest_code(&server, "anna@lorx.test").await;
    let res = web
        .post(
            "/api/v1/auth/resend-code",
            json!({ "email": "anna@lorx.test" }),
        )
        .await;
    assert_eq!(res.status(), 202);
    let second = server
        .mail
        .wait_for("anna@lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("is your Lorx code") && code_in(&m.subject) != first
        })
        .await
        .map(|m| code_in(&m.subject));
    let Some(second) = second else {
        // One in a million: the new code equals the old one.
        return;
    };
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": first }),
        )
        .await;
    assert_eq!(res.status(), 400, "the old code stopped working");
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": second }),
        )
        .await;
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn resend_answers_the_same_for_unknown_addresses() {
    let server = TestServer::start().await;
    let res = server
        .web()
        .post(
            "/api/v1/auth/resend-code",
            json!({ "email": "nobody@lorx.test" }),
        )
        .await;
    assert_eq!(res.status(), 202);
}

#[tokio::test]
async fn nothing_exists_until_the_address_is_proven() {
    let server = TestServer::start().await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    assert!(!server.state.store.username_exists("anna").await.unwrap());
    // The password chosen at sign-up opens nothing yet, and the answer is the ordinary one.
    let res = web
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": PASSWORD }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::UNAUTHORIZED, "invalid_credentials".into())
    );

    let code = latest_code(&server, "anna@lorx.test").await;
    let res = web
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": code }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let other = web.fresh();
    let res = other
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna@lorx.test", "password": PASSWORD }),
        )
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(other.get("/api/v1/me").await.status(), 200);
}

#[tokio::test]
async fn unknown_accounts_and_wrong_passwords_look_the_same() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();

    let mut unknown = Vec::new();
    let mut wrong = Vec::new();
    for i in 0..3 {
        let t = Instant::now();
        let a = web
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": format!("ghost{i}@lorx.test"), "password": PASSWORD }),
            )
            .await;
        unknown.push(t.elapsed());
        let (sa, ba) = (a.status(), a.json::<Value>().await.unwrap());
        let t = Instant::now();
        let b = web
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna@lorx.test", "password": "not the password" }),
            )
            .await;
        wrong.push(t.elapsed());
        let (sb, bb) = (b.status(), b.json::<Value>().await.unwrap());
        assert_eq!(
            (sa, sb),
            (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED)
        );
        assert_eq!(ba["error"]["code"], bb["error"]["code"]);
        assert_eq!(ba["error"]["message"], bb["error"]["message"]);
    }
    unknown.sort();
    wrong.sort();
    let (u, w) = (unknown[1].as_secs_f64(), wrong[1].as_secs_f64());
    let ratio = u.max(w) / u.min(w);
    assert!(
        ratio < 2.0,
        "median unknown {u:.3}s vs wrong password {w:.3}s: the difference would reveal accounts"
    );
}

#[tokio::test]
async fn signing_up_with_a_registered_email_looks_like_success_and_tells_the_owner() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let fresh = signup(&server.web(), "brand-new", "new@lorx.test").await;
    let res = signup(&server.web(), "someone-else", "Anna@Lorx.test").await;
    assert_eq!(res.status(), 202);
    assert_eq!(
        cookie_names(&res),
        cookie_names(&fresh),
        "the same cookies either way"
    );
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["pending_verification"], true);
    let notice = server
        .mail
        .wait_for("Anna@Lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("tried to sign up")
        })
        .await;
    assert!(notice.is_some(), "the owner is told");
    assert!(
        !server
            .state
            .store
            .username_exists("someone-else")
            .await
            .unwrap(),
        "no second account"
    );
}

#[tokio::test]
async fn usernames_are_unique_regardless_of_case_and_validated() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let res = signup(&server.web(), "ANNA", "other@lorx.test").await;
    assert_eq!(res.status(), 422);
    let body: Value = res.json().await.unwrap();
    assert_eq!(
        body["error"]["fields"]["username"],
        "That username is taken."
    );

    let res = server
        .web()
        .post(
            "/api/v1/auth/signup",
            json!({ "kind": "team", "name": "", "username": "-bad", "email": "nope", "password": "short",
                    "plan": "moon", "accept_terms": false }),
        )
        .await;
    assert_eq!(res.status(), 422);
    let body: Value = res.json().await.unwrap();
    let fields = body["error"]["fields"].as_object().unwrap();
    for f in [
        "name",
        "username",
        "email",
        "password",
        "plan",
        "accept_terms",
        "team_name",
    ] {
        assert!(fields.contains_key(f), "{f} flagged: {fields:?}");
    }
}

#[tokio::test]
async fn cloud_sign_ups_join_the_waitlist_once_verified() {
    let server = TestServer::start().await;
    let web = server.web();
    let res = web
        .post(
            "/api/v1/auth/signup",
            json!({ "kind": "personal", "name": "Tomi", "username": "tomi", "email": "tomi@lorx.test",
                    "password": PASSWORD, "plan": "cloud", "accept_terms": true }),
        )
        .await;
    assert_eq!(res.status(), 202);
    assert!(
        !server
            .state
            .store
            .on_waitlist("tomi@lorx.test")
            .await
            .unwrap(),
        "an unproven address joins nothing"
    );
    let code = latest_code(&server, "tomi@lorx.test").await;
    assert_eq!(verify(&web, "tomi@lorx.test", &code).await.status(), 200);
    assert!(
        server
            .state
            .store
            .on_waitlist("TOMI@lorx.test")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn signing_out_ends_the_session() {
    let server = TestServer::start().await;
    let web = verified(&server, "anna", "anna@lorx.test").await;
    let res = web.post("/api/v1/auth/signout", json!({})).await;
    assert_eq!(res.status(), 204);
    let id = rid(&res);
    assert_eq!(audit_actions(&server, &id).await, ["auth.signout"]);
    assert_eq!(web.get("/api/v1/me").await.status(), 401);
}

#[tokio::test]
async fn remember_me_decides_how_long_the_cookie_lives() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    for (remember, expect_max_age) in [(false, false), (true, true)] {
        let res = server
            .web()
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna", "password": PASSWORD, "remember": remember }),
            )
            .await;
        let cookie = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .find(|c| c.starts_with("lorx_session="))
            .expect("session cookie");
        assert!(
            cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"),
            "{cookie}"
        );
        assert_eq!(cookie.contains("Max-Age"), expect_max_age, "{cookie}");
    }
}

#[tokio::test]
async fn unsafe_requests_need_the_csrf_header() {
    let server = TestServer::start().await;
    let web = server.web();
    let res = web
        .post_without_csrf(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "x", "password": "y" }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::FORBIDDEN, "csrf_failed".into())
    );
    // A header that does not match the cookie fails too.
    let res = web
        .http()
        .post(web.url("/api/v1/auth/signin"))
        .header("x-csrf-token", "forged")
        .json(&json!({ "username_or_email": "x", "password": "y" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        error_code(res).await,
        (StatusCode::FORBIDDEN, "csrf_failed".into())
    );
}

#[tokio::test]
async fn repeated_failures_on_one_account_are_rate_limited() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();
    for _ in 0..10 {
        let res = web
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna", "password": "nope" }),
            )
            .await;
        assert_eq!(res.status(), 401);
    }
    let res = web
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "ANNA", "password": PASSWORD }),
        )
        .await;
    assert_eq!(res.status(), 429);
    assert!(res.headers().contains_key("retry-after"));
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");
    assert!(body["error"]["retry_after"].as_u64().unwrap() > 0);
}

async fn reset_link(server: &TestServer, email: &str) -> String {
    let mail = server
        .mail
        .wait_for(email, Duration::from_secs(3), |m| {
            m.subject.contains("Reset your Lorx password")
        })
        .await
        .expect("reset email");
    let url = mail
        .text
        .split_whitespace()
        .find(|w| w.contains("/reset-password?token="))
        .expect("link")
        .to_owned();
    url.split("token=").nth(1).unwrap().to_owned()
}

#[tokio::test]
async fn a_reset_link_works_once_and_signs_out_every_session() {
    let server = TestServer::start().await;
    let first = verified(&server, "anna", "anna@lorx.test").await;
    let second = server.web();
    second
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": PASSWORD }),
        )
        .await;
    assert_eq!(second.get("/api/v1/me").await.status(), 200);

    let web = server.web();
    assert_eq!(
        web.post(
            "/api/v1/auth/password/forgot",
            json!({ "email": "anna@lorx.test" })
        )
        .await
        .status(),
        202
    );
    let token = reset_link(&server, "anna@lorx.test").await;

    // A rejected password does not use the link up.
    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": token, "password": "short" }),
        )
        .await;
    assert_eq!(res.status(), 422);

    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": token, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(res.status(), 204);
    let id = rid(&res);
    assert_eq!(audit_actions(&server, &id).await, ["auth.password_reset"]);
    assert_eq!(
        first.get("/api/v1/me").await.status(),
        401,
        "every session signed out"
    );
    assert_eq!(second.get("/api/v1/me").await.status(), 401);
    assert!(
        server
            .mail
            .wait_for("anna@lorx.test", Duration::from_secs(3), |m| m
                .subject
                .contains("was changed"))
            .await
            .is_some()
    );

    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": token, "password": "yet another passphrase" }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "invalid_token".into()),
        "works once"
    );

    let res = web
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": PASSWORD }),
        )
        .await;
    assert_eq!(res.status(), 401, "the old password is gone");
    let res = web
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn a_reset_link_expires() {
    let server = TestServer::builder()
        .configure(|c| c.auth.reset_ttl_secs = 1)
        .start()
        .await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();
    web.post(
        "/api/v1/auth/password/forgot",
        json!({ "email": "anna@lorx.test" }),
    )
    .await;
    let token = reset_link(&server, "anna@lorx.test").await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": token, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "invalid_token".into())
    );
}

#[tokio::test]
async fn forgot_password_answers_the_same_for_unknown_addresses() {
    let server = TestServer::start().await;
    let res = server
        .web()
        .post(
            "/api/v1/auth/password/forgot",
            json!({ "email": "ghost@lorx.test" }),
        )
        .await;
    assert_eq!(res.status(), 202);
    assert!(
        server
            .mail
            .wait_for("ghost@lorx.test", Duration::from_millis(300), |_| true)
            .await
            .is_none()
    );
}

#[tokio::test]
async fn every_auth_request_writes_exactly_one_audit_event() {
    let server = TestServer::start().await;
    let web = verified(&server, "anna", "anna@lorx.test").await;
    let other = server.web();
    let cases: Vec<(reqwest::Response, &str)> = vec![
        (
            other
                .post(
                    "/api/v1/auth/signin",
                    json!({ "username_or_email": "anna", "password": "nope" }),
                )
                .await,
            "auth.signin_failed",
        ),
        (
            other
                .post(
                    "/api/v1/auth/signin",
                    json!({ "username_or_email": "anna", "password": PASSWORD }),
                )
                .await,
            "auth.signin",
        ),
        (
            other
                .post(
                    "/api/v1/auth/resend-code",
                    json!({ "email": "anna@lorx.test" }),
                )
                .await,
            "auth.code_resent",
        ),
        (
            other
                .post(
                    "/api/v1/auth/password/forgot",
                    json!({ "email": "anna@lorx.test" }),
                )
                .await,
            "auth.password_reset_requested",
        ),
        (
            other
                .post(
                    "/api/v1/auth/password/reset",
                    json!({ "token": "nope", "password": "a brand new passphrase" }),
                )
                .await,
            "auth.password_reset_failed",
        ),
        (
            web.post("/api/v1/auth/signout", json!({})).await,
            "auth.signout",
        ),
    ];
    for (res, action) in cases {
        let id = rid(&res);
        assert_eq!(audit_actions(&server, &id).await, [action], "request {id}");
    }
}

#[tokio::test]
async fn you_can_read_your_own_security_events_newest_first_in_pages() {
    let server = TestServer::start().await;
    let web = verified(&server, "anna", "anna@lorx.test").await;
    server
        .web()
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": "nope" }),
        )
        .await;
    let page: Value = web
        .get("/api/v1/user/security-events?limit=1")
        .await
        .json()
        .await
        .unwrap();
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["action"], "auth.signin_failed", "newest first");
    assert_eq!(items[0]["actor"], "anonymous");
    let cursor = page["next_cursor"].as_str().expect("more pages");
    let rest: Value = web
        .get(&format!(
            "/api/v1/user/security-events?limit=10&cursor={cursor}"
        ))
        .await
        .json()
        .await
        .unwrap();
    let actions: Vec<&str> = rest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    // The sign-up itself happened before the account existed; verification is its first event.
    assert_eq!(actions, ["auth.email_verified"]);
    assert!(rest["next_cursor"].is_null());
    assert_eq!(
        server
            .web()
            .get("/api/v1/user/security-events")
            .await
            .status(),
        401
    );
}

#[tokio::test]
async fn closed_sign_up_refuses_new_accounts() {
    let server = TestServer::builder()
        .configure(|c| c.auth.signup_open = false)
        .start()
        .await;
    let res = signup(&server.web(), "anna", "anna@lorx.test").await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::FORBIDDEN, "signup_closed".into())
    );
}

// ---- the security review's findings, each pinned by a test ------------------------------------

#[tokio::test]
async fn a_squatter_cannot_pre_hijack_an_address() {
    let server = TestServer::start().await;
    // The squatter registers the victim's address with a password they know, and never verifies.
    let squatter = server.web();
    assert_eq!(
        signup(&squatter, "squatter", "victim@lorx.test")
            .await
            .status(),
        202
    );
    let squatter_code = latest_code(&server, "victim@lorx.test").await;

    // The victim, in their own browser, uses the code from their inbox: it is not theirs to use,
    // because the code only works with the squatter's browser nonce.
    let victim = server.web();
    let res = victim
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "victim@lorx.test", "code": squatter_code }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "invalid_code".into()),
        "no one is pulled into the squatter's account"
    );

    // The victim signs up for real; the squatter's pending sign-up reserved nothing.
    let res = victim
        .post(
            "/api/v1/auth/signup",
            json!({ "kind": "personal", "name": "Victim", "username": "victim", "email": "victim@lorx.test",
                    "password": "the victim's own passphrase", "plan": "self", "accept_terms": true }),
        )
        .await;
    assert_eq!(res.status(), 202);
    let code = server
        .mail
        .wait_for("victim@lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("is your Lorx code") && code_in(&m.subject) != squatter_code
        })
        .await
        .map(|m| code_in(&m.subject))
        .expect("a new code for the victim");
    let res = victim
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "victim@lorx.test", "code": code }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let me: Value = res.json().await.unwrap();
    assert_eq!(me["username"], "victim");

    // The squatter's account never existed, and their pending sign-up is dead: the address is
    // taken now.
    let res = squatter
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "squatter", "password": PASSWORD }),
        )
        .await;
    assert_eq!(res.status(), 401);
    let res = squatter
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "victim@lorx.test", "code": squatter_code }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::CONFLICT, "email_taken".into())
    );
    assert!(
        !server
            .state
            .store
            .username_exists("squatter")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn guessing_codes_without_the_browser_nonce_reveals_and_burns_nothing() {
    let server = TestServer::start().await;
    let owner = server.web();
    signup(&owner, "anna", "anna@lorx.test").await;
    let code = latest_code(&server, "anna@lorx.test").await;
    let attacker = server.web();
    for guess in 0..8 {
        let res = attacker
            .post(
                "/api/v1/auth/verify-email",
                json!({ "email": "anna@lorx.test", "code": format!("{guess:06}") }),
            )
            .await;
        assert_eq!(
            error_code(res).await,
            (StatusCode::BAD_REQUEST, "invalid_code".into())
        );
    }
    // An address with no account answers exactly the same.
    let res = attacker
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "ghost@lorx.test", "code": "123456" }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "invalid_code".into())
    );
    // The owner's code still works.
    let res = owner
        .post(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": code }),
        )
        .await;
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn a_spoofed_forwarded_for_neither_dodges_limits_nor_breaks_anything() {
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    let web = server.web();
    // The proxy appended the real client (203.0.113.7); the client sent a fresh fake each time.
    for i in 0..10 {
        let res = web
            .post_with(
                "/api/v1/auth/password/forgot",
                json!({ "email": "ghost@lorx.test" }),
                &[("x-forwarded-for", format!("198.51.100.{i}, 203.0.113.7"))],
            )
            .await;
        assert_eq!(res.status(), 202);
    }
    let res = web
        .post_with(
            "/api/v1/auth/password/forgot",
            json!({ "email": "ghost@lorx.test" }),
            &[("x-forwarded-for", "1.1.1.1, 203.0.113.7".into())],
        )
        .await;
    assert_eq!(
        res.status(),
        429,
        "the limit follows the real client, not the spoofed entry"
    );

    // Junk in the header falls back to the connection's address instead of failing.
    let res = web
        .post_with(
            "/api/v1/auth/password/forgot",
            json!({ "email": "ghost@lorx.test" }),
            &[("x-forwarded-for", "x".repeat(300))],
        )
        .await;
    assert_eq!(res.status(), 202);
    let id = rid(&res);
    let events = server.state.store.audit_by_request(&id).await.unwrap();
    assert_eq!(events[0].ip.as_deref(), Some("127.0.0.1"));
}

#[tokio::test]
async fn completing_a_reset_retires_every_other_link() {
    let server = TestServer::builder().start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();
    web.post(
        "/api/v1/auth/password/forgot",
        json!({ "email": "anna@lorx.test" }),
    )
    .await;
    let first = reset_link(&server, "anna@lorx.test").await;
    // A second request within the minute sends nothing more (quietly); after the store has a
    // second link from another path, using one must kill the other. Make a second link directly.
    let second_token = "second-token-for-this-test";
    let user = server
        .state
        .store
        .user_by_login("anna")
        .await
        .unwrap()
        .unwrap();
    server
        .state
        .store
        .create_password_reset(
            &user.id,
            &lorx_server::auth::tokens::sha256_hex(second_token),
            chrono::Duration::minutes(30),
            None,
        )
        .await
        .unwrap();
    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": second_token, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(res.status(), 204);
    let res = web
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": first, "password": "an attacker's passphrase" }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::BAD_REQUEST, "invalid_token".into())
    );
}

#[tokio::test]
async fn forgot_password_sends_at_most_one_email_a_minute_without_blocking_anyone() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();
    for _ in 0..4 {
        assert_eq!(
            web.post(
                "/api/v1/auth/password/forgot",
                json!({ "email": "anna@lorx.test" })
            )
            .await
            .status(),
            202
        );
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let resets = server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.subject.contains("Reset your Lorx password"))
        .count();
    assert_eq!(resets, 1);
}

#[tokio::test]
async fn existing_owners_get_at_most_one_sign_up_notice_an_hour() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    for i in 0..3 {
        assert_eq!(
            signup(&server.web(), &format!("other{i}"), "anna@lorx.test")
                .await
                .status(),
            202
        );
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let notices = server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.subject.contains("tried to sign up"))
        .count();
    assert_eq!(notices, 1);
}

#[tokio::test]
async fn the_owners_browser_is_not_locked_out_by_someone_elses_guesses() {
    let server = TestServer::start().await;
    let owner = verified(&server, "anna", "anna@lorx.test").await;
    let attacker = server.web();
    for _ in 0..10 {
        attacker
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna", "password": "guess" }),
            )
            .await;
    }
    let res = attacker
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "ANNA", "password": "guess" }),
        )
        .await;
    assert_eq!(res.status(), 429, "the name is normalised");
    // The owner's browser, which has signed in before, still gets in.
    let res = owner
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": PASSWORD }),
        )
        .await;
    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn the_lockout_does_not_link_an_email_to_a_username() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let attacker = server.web();
    for email in ["anna@lorx.test", "other@lorx.test"] {
        for _ in 0..10 {
            attacker
                .post(
                    "/api/v1/auth/signin",
                    json!({ "username_or_email": email, "password": "guess" }),
                )
                .await;
        }
    }
    // Exhausting the email changes nothing for the username, whether or not they share an
    // account.
    let res = attacker
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": "guess" }),
        )
        .await;
    assert_eq!(res.status(), 401);
}

struct FailingMailer;

#[async_trait::async_trait]
impl lorx_server::mail::Mailer for FailingMailer {
    async fn send(&self, _: lorx_server::mail::Email) -> anyhow::Result<()> {
        anyhow::bail!("provider down")
    }
}

#[tokio::test]
async fn a_mail_outage_answers_exactly_like_success() {
    let server = TestServer::builder()
        .mailer(std::sync::Arc::new(FailingMailer))
        .start()
        .await;
    let web = server.web();
    let res = signup(&web, "anna", "anna@lorx.test").await;
    let id = rid(&res);
    assert_eq!(
        res.status(),
        202,
        "the answer cannot depend on the provider"
    );
    assert_eq!(cookie_names(&res), ["lorx_signup"]);
    let body: Value = res.json().await.unwrap();
    assert_eq!(
        body,
        json!({ "pending_verification": true, "email": "anna@lorx.test" })
    );
    assert_eq!(audit_actions(&server, &id).await, ["auth.signup"]);
    // Resend works the same way: the user can try again once the provider is back.
    let res = web.post("/api/v1/auth/resend-code", json!({})).await;
    assert_eq!(res.status(), 202);
}

#[tokio::test]
async fn refused_requests_are_audited_too() {
    let server = TestServer::start().await;
    let web = server.web();
    let invalid = web
        .post("/api/v1/auth/signup", json!({ "kind": "personal", "name": "", "username": "-", "email": "x", "password": "x", "plan": "self", "accept_terms": false }))
        .await;
    let forged = web
        .post_without_csrf(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "a", "password": "b" }),
        )
        .await;
    // The first refusal of a burst is the one recorded (see the flood test below).
    let mut limited = None;
    for _ in 0..11 {
        let res = web
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "a", "password": "b" }),
            )
            .await;
        if res.status() == 429 {
            limited = Some(res);
            break;
        }
    }
    let limited = limited.expect("the account limit trips on the eleventh attempt");
    for (res, action, code) in [
        (invalid, "auth.signup_rejected", "validation_failed"),
        (forged, "auth.signin_rejected", "csrf_failed"),
        (limited, "auth.signin_rejected", "rate_limited"),
    ] {
        let events = server
            .state
            .store
            .audit_by_request(&rid(&res))
            .await
            .unwrap();
        assert_eq!(events.len(), 1, "{action}");
        assert_eq!(events[0].action, action);
        assert_eq!(events[0].details["code"], code);
    }
}

#[tokio::test]
async fn used_and_lapsed_sign_ups_are_cleaned_up() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let pending = server.web();
    signup(&pending, "tomi", "tomi@lorx.test").await;
    let code = latest_code(&server, "tomi@lorx.test").await;
    let removed = server
        .state
        .store
        .delete_stale_pending_signups()
        .await
        .unwrap();
    assert_eq!(removed, 1, "only the used one");
    assert_eq!(
        verify(&pending, "tomi@lorx.test", &code).await.status(),
        200,
        "a live sign-up survives the sweep"
    );

    let lapsed = TestServer::builder()
        .configure(|c| c.auth.signup_ttl_hours = 0)
        .start()
        .await;
    let web = lapsed.web();
    signup(&web, "late", "late@lorx.test").await;
    let code = latest_code(&lapsed, "late@lorx.test").await;
    assert_eq!(
        error_code(verify(&web, "late@lorx.test", &code).await).await,
        (StatusCode::BAD_REQUEST, "invalid_code".into()),
        "a lapsed sign-up cannot be verified"
    );
    assert_eq!(
        lapsed
            .state
            .store
            .delete_stale_pending_signups()
            .await
            .unwrap(),
        1
    );
}

// ---- the second review's findings ----------------------------------------------------------

#[tokio::test]
async fn two_people_can_try_one_username_and_the_first_to_verify_gets_it() {
    let server = TestServer::start().await;
    let (a, b) = (server.web(), server.web());
    assert_eq!(signup(&a, "anna", "a@lorx.test").await.status(), 202);
    assert_eq!(
        signup(&b, "anna", "b@lorx.test").await.status(),
        202,
        "a pending sign-up reserves nothing, so nobody can squat a name"
    );
    let code_a = latest_code(&server, "a@lorx.test").await;
    let code_b = latest_code(&server, "b@lorx.test").await;
    assert_eq!(verify(&b, "b@lorx.test", &code_b).await.status(), 200);
    assert_eq!(
        error_code(verify(&a, "a@lorx.test", &code_a).await).await,
        (StatusCode::CONFLICT, "username_taken".into())
    );
    // The loser's address is still free to sign up with another name.
    assert_eq!(signup(&a, "anna2", "a@lorx.test").await.status(), 202);
    let code = server
        .mail
        .wait_for("a@lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("is your Lorx code") && code_in(&m.subject) != code_a
        })
        .await
        .map(|m| code_in(&m.subject))
        .expect("a second code");
    assert_eq!(verify(&a, "a@lorx.test", &code).await.status(), 200);
}

#[tokio::test]
async fn a_strangers_resend_neither_mails_nor_burns_the_owners_code() {
    let server = TestServer::builder()
        .configure(|c| c.auth.resend_cooldown_secs = 0)
        .start()
        .await;
    let owner = server.web();
    signup(&owner, "anna", "anna@lorx.test").await;
    let code = latest_code(&server, "anna@lorx.test").await;
    // One stranger has no sign-up at all; another has their own pending sign-up for the very
    // same address.
    let bare = server.web();
    let rival = server.web();
    signup(&rival, "rival", "anna@lorx.test").await;
    for _ in 0..3 {
        for who in [&bare, &rival] {
            let res = who
                .post(
                    "/api/v1/auth/resend-code",
                    json!({ "email": "anna@lorx.test" }),
                )
                .await;
            assert_eq!(res.status(), 202);
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The owner's code is untouched: only the owner's browser could replace it.
    assert_eq!(verify(&owner, "anna@lorx.test", &code).await.status(), 200);
}

#[tokio::test]
async fn a_resend_inside_the_cooldown_keeps_the_code_working() {
    let server = TestServer::start().await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    let code = latest_code(&server, "anna@lorx.test").await;
    let res = web.post("/api/v1/auth/resend-code", json!({})).await;
    assert_eq!(res.status(), 202);
    let id = rid(&res);
    let events = server.state.store.audit_by_request(&id).await.unwrap();
    assert_eq!(events[0].details["sent"], false);
    assert_eq!(verify(&web, "anna@lorx.test", &code).await.status(), 200);
}

#[tokio::test]
async fn codes_stop_after_the_send_cap() {
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.resend_cooldown_secs = 0;
            c.auth.max_code_sends = 2;
        })
        .start()
        .await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    for _ in 0..4 {
        web.post("/api/v1/auth/resend-code", json!({})).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let codes = server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.subject.contains("is your Lorx code"))
        .count();
    assert_eq!(codes, 2);
}

#[tokio::test]
async fn an_expired_code_can_be_replaced_while_the_sign_up_lives() {
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.code_ttl_secs = 1;
            c.auth.resend_cooldown_secs = 0;
        })
        .start()
        .await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    let first = latest_code(&server, "anna@lorx.test").await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        error_code(verify(&web, "anna@lorx.test", &first).await).await,
        (StatusCode::BAD_REQUEST, "code_expired".into())
    );
    web.post("/api/v1/auth/resend-code", json!({})).await;
    let Some(second) = server
        .mail
        .wait_for("anna@lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("is your Lorx code") && code_in(&m.subject) != first
        })
        .await
        .map(|m| code_in(&m.subject))
    else {
        return; // One in a million: the same code again.
    };
    assert_eq!(verify(&web, "anna@lorx.test", &second).await.status(), 200);
}

#[tokio::test]
async fn a_password_reset_moves_the_known_device_to_the_resetting_browser() {
    let server = TestServer::start().await;
    // The old browser is known to the account (it verified there).
    let old = verified(&server, "anna", "anna@lorx.test").await;
    old.post(
        "/api/v1/auth/password/forgot",
        json!({ "email": "anna@lorx.test" }),
    )
    .await;
    let token = reset_link(&server, "anna@lorx.test").await;
    let resetting = server.web();
    let res = resetting
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": token, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(res.status(), 204);
    // Someone exhausts the login's attempts from elsewhere...
    let attacker = server.web();
    for _ in 0..10 {
        attacker
            .post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna", "password": "guess" }),
            )
            .await;
    }
    let signin = json!({ "username_or_email": "anna", "password": "a brand new passphrase" });
    // ...a device cookie from before the reset (perhaps a stolen copy) exempts nobody...
    assert_eq!(
        old.post("/api/v1/auth/signin", signin.clone())
            .await
            .status(),
        429
    );
    // ...and the browser that completed the reset still gets in.
    assert_eq!(
        resetting.post("/api/v1/auth/signin", signin).await.status(),
        200
    );
}

#[tokio::test]
async fn parallel_guesses_cannot_exceed_the_account_limit() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = std::sync::Arc::new(server.web());
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..25 {
        let web = web.clone();
        set.spawn(async move {
            web.post(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "anna", "password": "guess" }),
            )
            .await
            .status()
        });
    }
    let mut checked = 0;
    let mut limited = 0;
    while let Some(status) = set.join_next().await {
        match status.unwrap() {
            StatusCode::UNAUTHORIZED => checked += 1,
            StatusCode::TOO_MANY_REQUESTS => limited += 1,
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!(
        (checked, limited),
        (10, 15),
        "exactly ten passwords were checked"
    );
}

#[tokio::test]
async fn forwarded_for_split_across_header_lines_is_read_whole() {
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    let res = server
        .web()
        .post_with(
            "/api/v1/auth/password/forgot",
            json!({ "email": "ghost@lorx.test" }),
            &[
                ("x-forwarded-for", "198.51.100.9".into()),
                ("x-forwarded-for", "203.0.113.7".into()),
            ],
        )
        .await;
    assert_eq!(res.status(), 202);
    let events = server
        .state
        .store
        .audit_by_request(&rid(&res))
        .await
        .unwrap();
    assert_eq!(
        events[0].ip.as_deref(),
        Some("203.0.113.7"),
        "the proxy's entry is the last line, not the first"
    );
}

#[tokio::test]
async fn a_flood_of_refused_requests_writes_one_event_a_minute() {
    let server = TestServer::start().await;
    let web = server.web();
    let mut ids = Vec::new();
    for _ in 0..5 {
        let res = web
            .post_without_csrf(
                "/api/v1/auth/signin",
                json!({ "username_or_email": "a", "password": "b" }),
            )
            .await;
        assert_eq!(res.status(), 403);
        ids.push(rid(&res));
    }
    let mut written = 0;
    for id in &ids {
        written += server.state.store.audit_by_request(id).await.unwrap().len();
    }
    assert_eq!(written, 1, "the first of the burst is kept");
}

#[tokio::test]
async fn verify_and_resend_cannot_tell_a_registered_address_from_a_free_one() {
    let server = TestServer::builder()
        .configure(|c| c.auth.resend_cooldown_secs = 0)
        .start()
        .await;
    verified(&server, "anna", "anna@lorx.test").await;
    let mut answers = Vec::new();
    for (name, email) in [("someone", "anna@lorx.test"), ("fresh", "free@lorx.test")] {
        let web = server.web();
        let res = signup(&web, name, email).await;
        let cookies = cookie_names(&res);
        let mut seen = vec![res.status().as_u16().to_string(), cookies.join(",")];
        for _ in 0..6 {
            let (status, code) = error_code(verify(&web, email, "000000").await).await;
            seen.push(format!("{status}:{code}"));
        }
        let res = web.post("/api/v1/auth/resend-code", json!({})).await;
        seen.push(res.status().as_u16().to_string());
        let (status, code) = error_code(verify(&web, email, "000000").await).await;
        seen.push(format!("{status}:{code}"));
        answers.push(seen);
    }
    // "000000" could be the free address's real code, one time in a million.
    if !answers[1].iter().any(|a| a.starts_with("200")) {
        assert_eq!(answers[0], answers[1]);
    }
    assert_eq!(
        answers[0][7], "400 Bad Request:code_expired",
        "{:?}",
        answers[0]
    );
}

#[tokio::test]
async fn a_registered_address_is_never_taken_over_by_a_second_sign_up() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let web = server.web();
    signup(&web, "someone", "anna@lorx.test").await;
    // No code was ever mailed for this sign-up; even the right one would not complete it.
    let pending = server.state.store.user_by_login("someone").await.unwrap();
    assert!(pending.is_none());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let codes = server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.subject.contains("is your Lorx code"))
        .count();
    assert_eq!(codes, 1, "only anna's own code, from her sign-up");
}

#[tokio::test]
async fn one_address_gets_at_most_five_codes_an_hour() {
    let server = TestServer::start().await;
    for i in 0..7 {
        signup(&server.web(), &format!("flood{i}"), "target@lorx.test").await;
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let codes = server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.to == "target@lorx.test")
        .count();
    assert_eq!(codes, 5);
}

#[tokio::test]
async fn sign_up_takes_as_long_for_a_registered_address_as_for_a_free_one() {
    let server = TestServer::start().await;
    verified(&server, "anna", "anna@lorx.test").await;
    let mut taken = Vec::new();
    let mut free = Vec::new();
    // Four rounds: with the verified sign-up, nine sign-ups stay inside the per-IP limit of ten
    // an hour.
    for i in 0..4 {
        let t = Instant::now();
        assert_eq!(
            signup(&server.web(), &format!("a{i}"), "anna@lorx.test")
                .await
                .status(),
            202
        );
        taken.push(t.elapsed());
        let t = Instant::now();
        assert_eq!(
            signup(
                &server.web(),
                &format!("b{i}"),
                &format!("free{i}@lorx.test")
            )
            .await
            .status(),
            202
        );
        free.push(t.elapsed());
    }
    taken.sort();
    free.sort();
    let (a, b) = (taken[1].as_secs_f64(), free[1].as_secs_f64());
    assert!(
        a.max(b) / a.min(b) < 1.5,
        "median registered {a:.3}s vs free {b:.3}s"
    );
}

// ---- the fourth review's findings ----------------------------------------------------------

async fn signup_from(web: &WebClient, username: &str, email: &str, ip: &str) -> reqwest::Response {
    web.post_with(
        "/api/v1/auth/signup",
        json!({ "kind": "personal", "name": "Anna Okafor", "username": username, "email": email,
                "password": PASSWORD, "plan": "self", "accept_terms": true }),
        &[("x-forwarded-for", ip.to_owned())],
    )
    .await
}

fn codes_to(server: &TestServer, email: &str) -> usize {
    server
        .mail
        .sent()
        .into_iter()
        .filter(|m| m.to == email && m.subject.contains("is your Lorx code"))
        .count()
}

#[tokio::test]
async fn a_resend_that_cannot_send_leaves_the_inbox_code_working() {
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.proxy_hops = 1;
            c.auth.resend_cooldown_secs = 0;
        })
        .start()
        .await;
    let victim = server.web();
    signup_from(&victim, "anna", "anna@lorx.test", "198.51.100.1").await;
    let code = latest_code(&server, "anna@lorx.test").await;
    // Someone behind the same address uses up this source's mail budget for the address.
    for i in 0..4 {
        signup_from(
            &server.web(),
            &format!("x{i}"),
            "anna@lorx.test",
            "198.51.100.1",
        )
        .await;
    }
    let res = victim
        .post_with(
            "/api/v1/auth/resend-code",
            json!({}),
            &[("x-forwarded-for", "198.51.100.1".into())],
        )
        .await;
    assert_eq!(res.status(), 202);
    assert_eq!(verify(&victim, "anna@lorx.test", &code).await.status(), 200);
}

#[tokio::test]
async fn one_source_cannot_block_someone_elses_sign_up() {
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    for i in 0..8 {
        signup_from(
            &server.web(),
            &format!("x{i}"),
            "anna@lorx.test",
            "203.0.113.66",
        )
        .await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        codes_to(&server, "anna@lorx.test"),
        5,
        "the flooding source is capped"
    );
    let anna = server.web();
    signup_from(&anna, "anna", "anna@lorx.test", "198.51.100.1").await;
    let started = Instant::now();
    while codes_to(&server, "anna@lorx.test") < 6 {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "anna's own code still arrives"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let code = code_in(&server.mail.last_to("anna@lorx.test").unwrap().subject);
    let res = anna
        .post_with(
            "/api/v1/auth/verify-email",
            json!({ "email": "anna@lorx.test", "code": code }),
            &[("x-forwarded-for", "198.51.100.1".into())],
        )
        .await;
    assert_eq!(res.status(), 200);
}
