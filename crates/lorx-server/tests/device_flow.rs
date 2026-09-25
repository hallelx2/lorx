//! HAL-1480: the device flow (RFC 8628) end to end, as `bit auth login` uses it. Runs on
//! SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TEST_PASSWORD, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl hallelx2@mbp";

fn fast() -> lorx_testkit::Builder {
    // Poll as often as we like, except where a test is about the interval.
    TestServer::builder().configure(|c| c.auth.device_poll_interval_secs = 0)
}

async fn start(server: &TestServer) -> Value {
    start_with(server, json!({})).await
}

/// Starts a device sign-in; `extra` is merged into the request.
async fn start_with(server: &TestServer, extra: Value) -> Value {
    let mut body = json!({ "client_id": "bit", "scope": "repo",
                           "client": { "version": "0.3.1", "host": "hallelx2-mbp", "os": "macOS 15", "arch": "arm64" } });
    for (k, v) in extra.as_object().unwrap() {
        body[k] = v.clone();
    }
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/device/code"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    res.json().await.unwrap()
}

async fn poll(server: &TestServer, device_code: &str) -> (StatusCode, Value) {
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/token"))
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
            ("client_id", "bit"),
        ])
        .send()
        .await
        .unwrap();
    (res.status(), res.json().await.unwrap())
}

async fn refresh(server: &TestServer, token: &str) -> (StatusCode, Value) {
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/token"))
        .form(&[("grant_type", "refresh_token"), ("refresh_token", token)])
        .send()
        .await
        .unwrap();
    (res.status(), res.json().await.unwrap())
}

async fn approve(web: &WebClient, code: &str, body: Value) -> reqwest::Response {
    web.post(&format!("/api/v1/device/{code}/approve"), body)
        .await
}

async fn bearer(server: &TestServer, method: Method, path: &str, token: &str) -> reqwest::Response {
    reqwest::Client::new()
        .request(method, server.url(path))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
}

/// A device signed in as `web`'s account: returns (access, refresh).
async fn signed_in_device(server: &TestServer, web: &WebClient) -> (String, String) {
    let d = start(server).await;
    let code = d["user_code"].as_str().unwrap();
    assert_eq!(approve(web, code, json!({})).await.status(), 204);
    let (status, tokens) = poll(server, d["device_code"].as_str().unwrap()).await;
    assert_eq!(status, 200, "{tokens}");
    (
        tokens["access_token"].as_str().unwrap().to_owned(),
        tokens["refresh_token"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bit_auth_login_round_trip() {
    require_git();
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;

    // bit asks for a code, offering this machine's SSH key for signing.
    let d = start_with(&server, json!({ "ssh_signing_key": KEY })).await;
    let code = d["user_code"].as_str().unwrap().to_owned();
    assert!(code.len() == 9 && code.as_bytes()[4] == b'-', "{code}");
    assert!(d["verification_uri"].as_str().unwrap().ends_with("/device"));
    assert_eq!(
        d["verification_uri_complete"],
        format!("{}?code={code}", d["verification_uri"].as_str().unwrap())
    );
    assert_eq!(
        (d["expires_in"].as_i64(), d["interval"].as_i64()),
        (Some(900), Some(0))
    );
    let device_code = d["device_code"].as_str().unwrap().to_owned();

    // It polls while the person looks.
    let (status, body) = poll(&server, &device_code).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("authorization_pending"))
    );

    // The person sees what is asking, typing the code however they like.
    let shown: Value = anna
        .get(&format!(
            "/api/v1/device/{}",
            code.to_lowercase().replace('-', "")
        ))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(shown["client"]["host"], "hallelx2-mbp");
    assert_eq!(shown["client"]["version"], "0.3.1");
    assert_eq!(shown["cannot"], json!(["settings", "secrets", "access"]));
    assert!(
        shown["requested_capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "code:write")
    );

    assert_eq!(
        approve(&anna, &code, json!({ "ssh_signing_key": KEY }))
            .await
            .status(),
        204
    );
    let (status, tokens) = poll(&server, &device_code).await;
    assert_eq!(status, 200, "{tokens}");
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["ssh_key_added"], true);
    let access = tokens["access_token"].as_str().unwrap();
    assert!(access.starts_with("lorx_at_"));
    assert!(
        tokens["refresh_token"]
            .as_str()
            .unwrap()
            .starts_with("lorx_rt_")
    );

    // It may create repositories under its own account (`bit repo create`), and nothing under
    // another's.
    let made = reqwest::Client::new()
        .post(server.url("/api/v1/repos"))
        .bearer_auth(access)
        .json(&json!({ "name": "from-bit", "visibility": "private" }))
        .send()
        .await
        .unwrap();
    assert_eq!(made.status(), 201, "{}", made.text().await.unwrap());

    // The code is spent.
    let (status, body) = poll(&server, &device_code).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );

    // The device is the person at it: the whole profile, and it can clone and push.
    let me: Value = bearer(&server, Method::GET, "/api/v1/me", access)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (me["username"].as_str(), me["limited"].as_bool()),
        (Some("anna"), Some(false))
    );
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{access}@"), 1)
        + "/anna/app.git";
    let scratch = Git::new(server.scratch());
    scratch.run(&["clone", "-q", &url, "app"]);
    let work = Git::new(server.scratch().join("app"));
    std::fs::write(work.dir().join("b.txt"), "from bit").unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "from bit"]);
    work.run(&["push", "-q", "origin", "main"]);

    // A named session and the signing key are on the account.
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let sessions = server.state.store.live_sessions(&user.id).await.unwrap();
    assert!(
        sessions
            .iter()
            .any(|s| s.name == "bit 0.3.1 on hallelx2-mbp"),
        "{sessions:?}"
    );
    let keys = server.state.store.ssh_keys_of(&user.id).await.unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(
        (keys[0].usage, keys[0].title.as_str()),
        (lorx_db::KeyUse::Signing, "hallelx2-mbp")
    );
    assert!(keys[0].fingerprint.starts_with("SHA256:"));
}

#[tokio::test]
async fn deny_and_expiry_give_the_rfc_errors() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let d = start(&server).await;
    let code = d["user_code"].as_str().unwrap();
    assert_eq!(
        anna.post(&format!("/api/v1/device/{code}/deny"), json!({}))
            .await
            .status(),
        204
    );
    let (_, body) = poll(&server, d["device_code"].as_str().unwrap()).await;
    assert_eq!(body["error"], "access_denied");
    assert_eq!(
        anna.get(&format!("/api/v1/device/{code}")).await.status(),
        404,
        "a denied code stops working"
    );

    let short = TestServer::builder()
        .configure(|c| {
            c.auth.device_code_ttl_secs = 1;
            c.auth.device_poll_interval_secs = 0;
        })
        .start()
        .await;
    let web = short.sign_up("tomi").await;
    let d = start(&short).await;
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    let (_, body) = poll(&short, d["device_code"].as_str().unwrap()).await;
    assert_eq!(body["error"], "expired_token");
    let res = web
        .get(&format!(
            "/api/v1/device/{}",
            d["user_code"].as_str().unwrap()
        ))
        .await;
    assert_eq!(res.status(), 410);
    assert_eq!(
        approve(&web, d["user_code"].as_str().unwrap(), json!({}))
            .await
            .status(),
        410
    );
}

#[tokio::test]
async fn polling_faster_than_the_interval_slows_down() {
    let server = TestServer::start().await;
    let d = start(&server).await;
    let device_code = d["device_code"].as_str().unwrap();
    let (_, first) = poll(&server, device_code).await;
    assert_eq!(first["error"], "authorization_pending");
    let (_, second) = poll(&server, device_code).await;
    assert_eq!(second["error"], "slow_down");
}

#[tokio::test]
async fn a_refresh_token_used_twice_kills_the_family() {
    // No grace: the second use counts as theft at once.
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.device_poll_interval_secs = 0;
            c.auth.refresh_reuse_grace_secs = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let (_, r1) = signed_in_device(&server, &anna).await;

    let (status, second) = refresh(&server, &r1).await;
    assert_eq!(status, 200, "{second}");
    let (a2, r2) = (
        second["access_token"].as_str().unwrap().to_owned(),
        second["refresh_token"].as_str().unwrap().to_owned(),
    );
    assert_ne!(r1, r2, "rotated");
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &a2)
            .await
            .status(),
        200
    );

    // r1 again: someone replayed it. The whole family, and the session, go.
    let (status, body) = refresh(&server, &r1).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
    let (_, body) = refresh(&server, &r2).await;
    assert_eq!(
        body["error"], "invalid_grant",
        "the newer token died with the family"
    );
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &a2)
            .await
            .status(),
        401,
        "and so did its access token"
    );
}

#[tokio::test]
async fn a_device_cannot_touch_settings_secrets_or_access() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private" }),
    )
    .await;
    let (access, _) = signed_in_device(&server, &anna).await;
    for (method, path) in [
        (Method::GET, "/api/v1/user/tokens"),
        (Method::GET, "/api/v1/user/security-events"),
        (Method::POST, "/api/v1/auth/step-up"),
    ] {
        let res = bearer(&server, method.clone(), path, &access).await;
        assert_eq!(res.status(), 403, "{method} {path}");
    }
    let res = bearer(&server, Method::DELETE, "/api/v1/repos/anna/app", &access).await;
    assert_eq!(res.status(), 403, "no deleting repositories");
    // (Creating repositories under its own account is allowed: see the sign-in test.)
    // And it does not show up as a personal access token.
    let list: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    assert_eq!(list["items"], json!([]));
}

#[tokio::test]
async fn approving_needs_step_up_and_the_key_is_the_approvers_choice() {
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.step_up_grace_secs = 0;
            c.auth.device_poll_interval_secs = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    // A device cannot offer something that is not a key.
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/device/code"))
        .json(&json!({ "client_id": "bit", "ssh_signing_key": "ssh-rsa not-a-key" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"],
        "invalid_request"
    );
    // Nor a private key, which is refused and never kept.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("k");
    assert!(
        std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/device/code"))
        .json(&json!({ "client_id": "bit", "ssh_signing_key": std::fs::read_to_string(&path).unwrap() }))
        .send()
        .await
        .unwrap();
    let body = res.json::<Value>().await.unwrap();
    assert_eq!(body["error"], "invalid_request");
    assert!(!body.to_string().contains("PRIVATE KEY"));
    // A real key the server does not take (RSA under 3072 bits) does not stop the sign-in: the
    // device just offers no key.
    let weak = dir.path().join("weak");
    assert!(
        std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "rsa", "-b", "2048", "-N", "", "-f"])
            .arg(&weak)
            .status()
            .unwrap()
            .success()
    );
    let weak_pub = std::fs::read_to_string(weak.with_extension("pub")).unwrap();
    let d = start_with(&server, json!({ "ssh_signing_key": weak_pub })).await;
    let pending: Value = anna
        .get(&format!(
            "/api/v1/device/{}",
            d["user_code"].as_str().unwrap()
        ))
        .await
        .json()
        .await
        .unwrap();
    assert!(pending["ssh_key_fingerprint"].is_null(), "{pending}");

    let d = start_with(&server, json!({ "ssh_signing_key": KEY })).await;
    let code = d["user_code"].as_str().unwrap();
    assert_eq!(
        approve(&anna, code, json!({})).await.status(),
        403,
        "step-up first"
    );
    let step: Value = anna
        .post("/api/v1/auth/step-up", json!({ "password": TEST_PASSWORD }))
        .await
        .json()
        .await
        .unwrap();
    let headers = [(
        "x-lorx-step-up",
        step["step_up_id"].as_str().unwrap().to_owned(),
    )];
    let res = anna
        .send_with(
            Method::POST,
            &format!("/api/v1/device/{code}/approve"),
            Some(json!({ "add_ssh_key": false })),
            &headers,
        )
        .await;
    assert_eq!(res.status(), 204);
    let (_, tokens) = poll(&server, d["device_code"].as_str().unwrap()).await;
    assert_eq!(tokens["ssh_key_added"], false, "declined");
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
            .ssh_keys_of(&user.id)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn codes_cannot_be_guessed() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let mut last = StatusCode::OK;
    for i in 0..21 {
        last = anna
            .get(&format!("/api/v1/device/BCDF-GH{:02}", i))
            .await
            .status();
        if last == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
        assert_eq!(last, StatusCode::NOT_FOUND);
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    // Anonymous visitors cannot look codes up at all.
    assert_eq!(
        server.web().get("/api/v1/device/BCDF-GHJK").await.status(),
        401
    );
}

#[tokio::test]
async fn the_oauth_endpoints_speak_rfc_6749() {
    let server = fast().start().await;
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/device/code"))
        .form(&[("client_id", "somebody-else")])
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"],
        "invalid_client"
    );
    // Form-encoded, no CSRF header, no cookies: as any OAuth client sends it.
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/device/code"))
        .form(&[
            ("client_id", "bit"),
            ("client_name", "bit"),
            ("client_host", "box"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/token"))
        .form(&[("grant_type", "password"), ("username", "x")])
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"],
        "unsupported_grant_type"
    );
    let (_, body) = poll(&server, "not-a-code").await;
    assert_eq!(body["error"], "invalid_grant");
}

#[tokio::test]
async fn signing_a_device_out_or_resetting_the_password_ends_it() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let (access, refresh_token) = signed_in_device(&server, &anna).await;
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/oauth/revoke"))
        .form(&[("token", refresh_token.as_str())])
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &access)
            .await
            .status(),
        401
    );

    // A second device, then a password reset: every session ends, devices included.
    let (access, refresh_token) = signed_in_device(&server, &anna).await;
    anna.post(
        "/api/v1/auth/password/forgot",
        json!({ "email": "anna@lorx.test" }),
    )
    .await;
    let mail = server
        .mail
        .wait_for("anna@lorx.test", std::time::Duration::from_secs(3), |m| {
            m.subject.contains("Reset your Lorx password")
        })
        .await
        .unwrap();
    let link = mail
        .text
        .split_whitespace()
        .find(|w| w.contains("token="))
        .unwrap()
        .to_owned();
    let reset = link.split("token=").nth(1).unwrap();
    server
        .web()
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": reset, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &access)
            .await
            .status(),
        401
    );
    let (_, body) = refresh(&server, &refresh_token).await;
    assert_eq!(body["error"], "invalid_grant");
}

// ---- the review's findings --------------------------------------------------------------

#[tokio::test]
async fn two_refreshes_at_once_do_not_sign_the_device_out() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let (_, r1) = signed_in_device(&server, &anna).await;
    let (a, b) = tokio::join!(refresh(&server, &r1), refresh(&server, &r1));
    let winner = [&a, &b]
        .into_iter()
        .find(|(s, _)| *s == StatusCode::OK)
        .expect("one refresh wins");
    let loser = [&a, &b].into_iter().find(|(s, _)| *s != StatusCode::OK);
    if let Some((_, body)) = loser {
        assert_eq!(body["error"], "invalid_grant");
    }
    let access = winner.1["access_token"].as_str().unwrap();
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", access)
            .await
            .status(),
        200,
        "the winner still works"
    );
    let (status, _) = refresh(&server, winner.1["refresh_token"].as_str().unwrap()).await;
    assert_eq!(status, 200, "and can refresh again");
}

#[tokio::test]
async fn revoking_is_not_mistaken_for_theft() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let (access, refresh_token) = signed_in_device(&server, &anna).await;
    // Revoke with the access token this time.
    reqwest::Client::new()
        .post(server.url("/api/v1/oauth/revoke"))
        .form(&[("token", access.as_str())])
        .send()
        .await
        .unwrap();
    let (_, body) = refresh(&server, &refresh_token).await;
    assert_eq!(body["error"], "invalid_grant");
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let actions: Vec<String> = server
        .state
        .store
        .audit_for_user(&user.id, None, 50)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    assert!(actions.contains(&"oauth.revoke".to_owned()), "{actions:?}");
    assert!(
        !actions.contains(&"oauth.refresh_reused".to_owned()),
        "a revoked token is not a stolen one: {actions:?}"
    );
}

#[tokio::test]
async fn a_disabled_account_cannot_refresh() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let (access, refresh_token) = signed_in_device(&server, &anna).await;
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    server
        .state
        .store
        .set_user_disabled(&user.id, true)
        .await
        .unwrap();
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &access)
            .await
            .status(),
        401
    );
    let (_, body) = refresh(&server, &refresh_token).await;
    assert_eq!(body["error"], "invalid_grant");
}

#[tokio::test]
async fn a_device_cannot_disguise_itself() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let d = start_with(
        &server,
        json!({ "client": { "name": "GitHub Desktop", "version": "9.9\u{202E}", "host": "work\u{202E}\u{200B}-laptop\nreally", "os": "macOS", "arch": "arm64" } }),
    )
    .await;
    let shown: Value = anna
        .get(&format!(
            "/api/v1/device/{}",
            d["user_code"].as_str().unwrap()
        ))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        shown["client"]["name"], "bit",
        "the name comes from the server's registry"
    );
    assert_eq!(shown["client"]["version"], "9.9");
    assert_eq!(shown["client"]["host"], "work-laptopreally");
}

#[tokio::test]
async fn a_device_must_be_approved_again_after_the_maximum_lifetime() {
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.device_poll_interval_secs = 0;
            c.auth.device_session_max_days = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let (_, refresh_token) = signed_in_device(&server, &anna).await;
    let (_, body) = refresh(&server, &refresh_token).await;
    assert_eq!(
        body["error"], "invalid_grant",
        "however often it refreshes, the session has an end"
    );
}

/// HAL-1485: a device's key joins the account's keys under the one-account-per-key rule.
#[tokio::test]
async fn a_devices_key_is_widened_on_its_owners_account_and_never_taken_from_another() {
    let server = fast().start().await;
    let anna = server.sign_up("anna").await;
    let bob = server.sign_up("bob").await;
    // anna already uses the key for git over SSH.
    let res = anna
        .post(
            "/api/v1/user/keys",
            json!({ "key": KEY, "usage": "auth", "name": "mbp" }),
        )
        .await;
    assert_eq!(res.status(), 201);

    // Her device offers it for signing: the key now does both.
    let d = start_with(&server, json!({ "ssh_signing_key": KEY })).await;
    assert_eq!(
        approve(&anna, d["user_code"].as_str().unwrap(), json!({}))
            .await
            .status(),
        204
    );
    let (_, tokens) = poll(&server, d["device_code"].as_str().unwrap()).await;
    assert_eq!(tokens["ssh_key_added"], true, "{tokens}");
    let keys: Value = anna.get("/api/v1/user/keys").await.json().await.unwrap();
    assert_eq!(keys["items"].as_array().unwrap().len(), 1);
    assert_eq!(keys["items"][0]["usage"], "both");

    // bob approving a device that offers anna's key gets no key: it is hers.
    let d = start_with(&server, json!({ "ssh_signing_key": KEY })).await;
    assert_eq!(
        approve(&bob, d["user_code"].as_str().unwrap(), json!({}))
            .await
            .status(),
        204
    );
    let (_, tokens) = poll(&server, d["device_code"].as_str().unwrap()).await;
    assert_eq!(tokens["ssh_key_added"], false, "{tokens}");
    let keys: Value = bob.get("/api/v1/user/keys").await.json().await.unwrap();
    assert!(keys["items"].as_array().unwrap().is_empty());
}
