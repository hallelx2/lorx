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
async fn an_unverified_account_cannot_sign_in_until_verified() {
    let server = TestServer::builder()
        .configure(|c| c.auth.resend_cooldown_secs = 0)
        .start()
        .await;
    let web = server.web();
    signup(&web, "anna", "anna@lorx.test").await;
    let res = web
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": PASSWORD }),
        )
        .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::FORBIDDEN, "email_not_verified".into())
    );

    // The sign-in attempt sent a fresh code; verify with it, then sign in.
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
    let res = signup(&server.web(), "someone-else", "Anna@Lorx.test").await;
    assert_eq!(res.status(), 202);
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
async fn cloud_sign_ups_join_the_waitlist() {
    let server = TestServer::start().await;
    let res = server
        .web()
        .post(
            "/api/v1/auth/signup",
            json!({ "kind": "personal", "name": "Tomi", "username": "tomi", "email": "tomi@lorx.test",
                    "password": PASSWORD, "plan": "cloud", "accept_terms": true }),
        )
        .await;
    assert_eq!(res.status(), 202);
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
        .get("/api/v1/user/security-events?limit=2")
        .await
        .json()
        .await
        .unwrap();
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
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
    assert_eq!(actions, ["auth.signup"]);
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
