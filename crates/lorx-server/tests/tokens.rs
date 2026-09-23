//! HAL-1481: personal access tokens. Creation and renewal (step-up, a session caller only),
//! Bearer authentication, scopes and permissions through permit(), revocation and expiry
//! within one request, last-used, and what a password reset does and does not touch.
//! Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_testkit::{TEST_PASSWORD, TestServer, WebClient};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

fn all_code(level: &str) -> Value {
    json!({ "code": level })
}

async fn make_token(web: &WebClient, body: Value) -> reqwest::Response {
    web.post("/api/v1/user/tokens", body).await
}

/// Creates a token and returns (token json, secret).
async fn token(web: &WebClient, scope: Value, permissions: Value) -> (Value, String) {
    let res = make_token(web, json!({ "name": "ci", "expires_in_days": 30, "repo_scope": scope, "permissions": permissions })).await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let body: Value = res.json().await.unwrap();
    (
        body["token"].clone(),
        body["secret"].as_str().unwrap().to_owned(),
    )
}

async fn bearer(
    server: &TestServer,
    method: Method,
    path: &str,
    secret: &str,
    body: Option<Value>,
) -> reqwest::Response {
    let mut req = reqwest::Client::new()
        .request(method, server.url(path))
        .bearer_auth(secret);
    if let Some(b) = body {
        req = req.json(&b);
    }
    req.send().await.unwrap()
}

async fn visible(res: reqwest::Response) -> (StatusCode, Value) {
    let status = res.status();
    let mut body: Value = res.json().await.unwrap();
    if let Some(e) = body.get_mut("error").and_then(Value::as_object_mut) {
        e.remove("request_id");
    }
    (status, body)
}

async fn code(res: reqwest::Response) -> (StatusCode, String) {
    let status = res.status();
    let body: Value = res.json().await.unwrap();
    (
        status,
        body["error"]["code"].as_str().unwrap_or("").to_owned(),
    )
}

async fn repo(web: &WebClient, name: &str, visibility: &str) -> Value {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": visibility }),
        )
        .await;
    assert_eq!(res.status(), 201);
    res.json().await.unwrap()
}

#[tokio::test]
async fn a_token_is_shown_once_and_authenticates_as_its_owner() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let (t, secret) = token(&anna, json!("all_mine"), all_code("read")).await;
    assert!(
        secret.starts_with("lorx_pat_") && secret.len() == 45,
        "{secret}"
    );
    assert_eq!(
        t["display"],
        format!("lorx_pat_…{}", &secret[secret.len() - 4..])
    );
    assert_eq!(t["status"], "active");
    assert_eq!(
        t["permissions"],
        json!({ "code": "read", "change_requests": "none", "issues": "none", "runs": "none", "releases": "none" })
    );

    let list: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert!(
        !list.to_string().contains(&secret),
        "the secret is never listed"
    );
    // Only a hash is stored: the token is found by the secret's SHA-256, never by the secret.
    let store = &server.state.store;
    let by_hash = store
        .token_by_hash(&lorx_server::auth::tokens::sha256_hex(&secret))
        .await
        .unwrap();
    assert_eq!(by_hash.map(|t| t.id), t["id"].as_str().map(str::to_owned));
    assert!(store.token_by_hash(&secret).await.unwrap().is_none());

    let me: Value = bearer(&server, Method::GET, "/api/v1/me", &secret, None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(me["username"], "anna");
}

#[tokio::test]
async fn creating_and_renewing_need_step_up_and_a_session() {
    let server = TestServer::builder()
        .configure(|c| c.auth.step_up_grace_secs = 0)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let body = json!({ "name": "ci", "expires_in_days": 30, "repo_scope": "all_mine", "permissions": all_code("write") });
    assert_eq!(
        code(make_token(&anna, body.clone()).await).await,
        (StatusCode::FORBIDDEN, "step_up_required".into())
    );

    let step: Value = anna
        .post("/api/v1/auth/step-up", json!({ "password": TEST_PASSWORD }))
        .await
        .json()
        .await
        .unwrap();
    let step = step["step_up_id"].as_str().unwrap().to_owned();
    let headers = [("x-lorx-step-up", step.clone())];
    let res = anna
        .send_with(
            Method::POST,
            "/api/v1/user/tokens",
            Some(body.clone()),
            &headers,
        )
        .await;
    assert_eq!(res.status(), 201);
    let created: Value = res.json().await.unwrap();
    let (id, secret) = (
        created["token"]["id"].as_str().unwrap().to_owned(),
        created["secret"].as_str().unwrap().to_owned(),
    );

    // A token can neither list, mint nor renew tokens.
    for (method, path, body) in [
        (Method::GET, "/api/v1/user/tokens".to_owned(), None),
        (
            Method::POST,
            "/api/v1/user/tokens".to_owned(),
            Some(body.clone()),
        ),
        (
            Method::POST,
            format!("/api/v1/user/tokens/{id}/renew"),
            None,
        ),
        (Method::DELETE, format!("/api/v1/user/tokens/{id}"), None),
    ] {
        let res = bearer(&server, method.clone(), &path, &secret, body).await;
        assert_eq!(
            code(res).await,
            (StatusCode::FORBIDDEN, "session_required".into()),
            "{method} {path}"
        );
    }

    let renew = format!("/api/v1/user/tokens/{id}/renew");
    assert_eq!(
        code(anna.post(&renew, json!({})).await).await,
        (StatusCode::FORBIDDEN, "step_up_required".into())
    );
    let before = created["token"]["expires_at"].as_str().unwrap().to_owned();
    let res = anna
        .send_with(Method::POST, &renew, Some(json!({})), &headers)
        .await;
    assert_eq!(res.status(), 200);
    let renewed: Value = res.json().await.unwrap();
    let (a, b) = (
        chrono::DateTime::parse_from_rfc3339(&before).unwrap(),
        chrono::DateTime::parse_from_rfc3339(renewed["expires_at"].as_str().unwrap()).unwrap(),
    );
    assert_eq!((b - a).num_days(), 30, "renewal adds 30 days");
    // Same secret, still working.
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &secret, None)
            .await
            .status(),
        200
    );
}

#[tokio::test]
async fn renewal_stops_at_a_year() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = make_token(&anna, json!({ "name": "long", "expires_in_days": 365, "repo_scope": "all_mine", "permissions": all_code("read") })).await;
    let t: Value = res.json().await.unwrap();
    let renew = format!(
        "/api/v1/user/tokens/{}/renew",
        t["token"]["id"].as_str().unwrap()
    );
    assert_eq!(
        code(anna.post(&renew, json!({})).await).await,
        (StatusCode::CONFLICT, "max_lifetime".into())
    );
}

#[tokio::test]
async fn scopes_and_permissions_decide_what_a_token_can_reach() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    repo(&anna, "app", "private").await;
    repo(&anna, "other", "private").await;
    repo(&tomi, "theirs", "public").await;

    let (_, only_app) = token(&anna, json!({ "repo": "anna/app" }), all_code("read")).await;
    let (_, issues_only) = token(&anna, json!("all_mine"), json!({ "issues": "write" })).await;

    assert_eq!(
        bearer(
            &server,
            Method::GET,
            "/api/v1/repos/anna/app",
            &only_app,
            None
        )
        .await
        .status(),
        200
    );
    // Another private repository does not exist for a token scoped elsewhere, exactly like a
    // missing one.
    let other = visible(
        bearer(
            &server,
            Method::GET,
            "/api/v1/repos/anna/other",
            &only_app,
            None,
        )
        .await,
    )
    .await;
    let missing = visible(
        bearer(
            &server,
            Method::GET,
            "/api/v1/repos/anna/nope",
            &only_app,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(other.0, StatusCode::NOT_FOUND);
    assert_eq!(other, missing);
    // Public repositories stay readable.
    assert_eq!(
        bearer(
            &server,
            Method::GET,
            "/api/v1/repos/tomi/theirs",
            &only_app,
            None
        )
        .await
        .status(),
        200
    );
    // A token that may touch issues can see the repository exists, but has no code access.
    let seen: Value = bearer(
        &server,
        Method::GET,
        "/api/v1/repos/anna/app",
        &issues_only,
        None,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(seen["viewer"]["can"], json!([]));
    // Tokens never administer: no deleting, no creating.
    assert_eq!(
        code(
            bearer(
                &server,
                Method::DELETE,
                "/api/v1/repos/anna/app",
                &only_app,
                None
            )
            .await
        )
        .await,
        (StatusCode::FORBIDDEN, "forbidden".into())
    );
    let res = bearer(
        &server,
        Method::POST,
        "/api/v1/repos",
        &only_app,
        Some(json!({ "name": "new", "visibility": "public" })),
    )
    .await;
    assert_eq!(
        code(res).await,
        (StatusCode::FORBIDDEN, "forbidden".into()),
        "and no CSRF header needed for a token"
    );
}

#[tokio::test]
async fn a_scope_must_name_one_of_your_repositories() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    repo(&tomi, "public-one", "public").await;
    repo(&tomi, "private-one", "private").await;
    let field = |res: Value| {
        res["error"]["fields"]["repo_scope"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    };
    let try_scope = |scope: Value| {
        let anna = anna.clone();
        async move {
            let res = make_token(&anna, json!({ "name": "x", "expires_in_days": 7, "repo_scope": scope, "permissions": all_code("read") })).await;
            assert_eq!(res.status(), 422);
            res.json::<Value>().await.unwrap()
        }
    };
    assert_eq!(
        field(try_scope(json!({ "repo": "tomi/public-one" })).await),
        "You can only scope a token to your own repositories."
    );
    // Someone's private repository is indistinguishable from a missing one.
    assert_eq!(
        field(try_scope(json!({ "repo": "tomi/private-one" })).await),
        "No such repository."
    );
    assert_eq!(
        field(try_scope(json!({ "repo": "tomi/missing" })).await),
        "No such repository."
    );
    assert!(field(try_scope(json!({ "org": "acme" })).await).starts_with("No organisation named"));

    let res = make_token(
        &anna,
        json!({ "name": "", "expires_in_days": 10, "repo_scope": "all_mine", "permissions": {} }),
    )
    .await;
    let body: Value = res.json().await.unwrap();
    let fields = body["error"]["fields"].as_object().unwrap();
    for f in ["name", "expires_in_days", "permissions"] {
        assert!(fields.contains_key(f), "{f}: {fields:?}");
    }
}

#[tokio::test]
async fn revoked_expired_and_malformed_tokens_are_refused_at_once() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let (t, secret) = token(&anna, json!("all_mine"), all_code("read")).await;
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &secret, None)
            .await
            .status(),
        200
    );

    let path = format!("/api/v1/user/tokens/{}", t["id"].as_str().unwrap());
    assert_eq!(
        anna.send_with(Method::DELETE, &path, None, &[])
            .await
            .status(),
        204
    );
    assert_eq!(
        code(bearer(&server, Method::GET, "/api/v1/me", &secret, None).await).await,
        (StatusCode::UNAUTHORIZED, "invalid_token".into())
    );
    let list: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    assert_eq!(
        list["items"][0]["status"], "revoked",
        "a revoked token stays listed until deleted"
    );
    assert_eq!(
        anna.send_with(Method::DELETE, &path, None, &[])
            .await
            .status(),
        204
    );
    let list: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 0);

    // An expired token (made directly in the store, since the API's shortest life is a week).
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let expired = lorx_server::auth::tokens::new_secret(lorx_server::auth::tokens::SecretKind::Pat);
    server
        .state
        .store
        .create_token(lorx_db::NewToken {
            user_id: &user.id,
            kind: lorx_core::TokenKind::Pat,
            name: "old",
            secret_hash: &lorx_server::auth::tokens::sha256_hex(&expired),
            last4: "xxxx",
            repo_scope: &lorx_core::RepoScope::AllMine,
            permissions: lorx_core::Permissions {
                code: lorx_core::Level::Read,
                ..Default::default()
            },
            ttl: chrono::Duration::seconds(-1),
            max_lifetime: chrono::Duration::days(365),
        })
        .await
        .unwrap();
    assert_eq!(
        code(bearer(&server, Method::GET, "/api/v1/me", &expired, None).await).await,
        (StatusCode::UNAUTHORIZED, "invalid_token".into())
    );

    // A typo breaks the checksum; another scheme is refused; neither falls back to anonymous.
    let mut typo = secret.clone().into_bytes();
    typo[12] = if typo[12] == b'a' { b'b' } else { b'a' };
    let typo = String::from_utf8(typo).unwrap();
    assert_eq!(
        code(bearer(&server, Method::GET, "/api/v1/me", &typo, None).await).await,
        (StatusCode::UNAUTHORIZED, "invalid_token".into())
    );
    let res = reqwest::Client::new()
        .get(server.url("/api/v1/me"))
        .basic_auth("anna", Some(TEST_PASSWORD))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn a_bad_bearer_token_never_borrows_the_browser_session() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    // The browser is signed in, but the request also carries a bad token: the token decides.
    let res = anna
        .send_with(
            Method::GET,
            "/api/v1/me",
            None,
            &[("authorization", "Bearer lorx_pat_nope".into())],
        )
        .await;
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn last_used_is_recorded_at_most_once_a_minute() {
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let (t, secret) = token(&anna, json!("all_mine"), all_code("read")).await;
    assert!(t["last_used_at"].is_null());
    let from = |ip: &str| {
        reqwest::Client::new()
            .get(server.url("/api/v1/me"))
            .bearer_auth(&secret)
            .header("x-forwarded-for", ip)
            .send()
    };
    from("203.0.113.5").await.unwrap();
    let first: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    let first = first["items"][0].clone();
    assert!(first["last_used_at"].is_string());
    assert_eq!(first["last_used_ip"], "203.0.113.5");
    tokio::time::sleep(Duration::from_millis(50)).await;
    from("203.0.113.6").await.unwrap();
    let second: Value = anna.get("/api/v1/user/tokens").await.json().await.unwrap();
    assert_eq!(
        second["items"][0]["last_used_at"], first["last_used_at"],
        "not rewritten within the minute"
    );
    assert_eq!(second["items"][0]["last_used_ip"], "203.0.113.5");
}

#[tokio::test]
async fn a_password_reset_leaves_tokens_working_and_lists_them() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let (_, secret) = token(&anna, json!("all_mine"), all_code("read")).await;
    anna.post(
        "/api/v1/auth/password/forgot",
        json!({ "email": "anna@lorx.test" }),
    )
    .await;
    let mail = server
        .mail
        .wait_for("anna@lorx.test", Duration::from_secs(3), |m| {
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
    let reset_token = link.split("token=").nth(1).unwrap();
    let res = server
        .web()
        .post(
            "/api/v1/auth/password/reset",
            json!({ "token": reset_token, "password": "a brand new passphrase" }),
        )
        .await;
    assert_eq!(res.status(), 204);
    assert_eq!(
        bearer(&server, Method::GET, "/api/v1/me", &secret, None)
            .await
            .status(),
        200
    );
    let changed = server
        .mail
        .wait_for("anna@lorx.test", Duration::from_secs(3), |m| {
            m.subject.contains("was changed")
        })
        .await
        .unwrap();
    assert!(
        changed.text.contains("These access tokens still work") && changed.text.contains("- ci"),
        "{}",
        changed.text
    );
}
