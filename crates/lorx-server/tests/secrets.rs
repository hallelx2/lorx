//! HAL-2342: secrets for actions, stored sealed. A repository's admins set, list and delete its
//! secrets from a browser session with step-up; an account does the same for its own. A value
//! goes in and never comes out, and the database holds only what the server's key can open.

use lorx_db::SecretScope;
use lorx_testkit::{TestServer, WebClient};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

/// A server with a secrets key in a file of its own.
async fn with_key() -> (TestServer, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("secrets.key");
    std::fs::write(&key, format!("{}\n", hex::encode([42u8; 32]))).unwrap();
    let server = TestServer::builder()
        .configure(move |c| c.secrets.master_key_file = Some(key))
        .start()
        .await;
    (server, dir)
}

async fn repo(web: &WebClient, name: &str) {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
}

async fn put(web: &WebClient, path: &str, value: &str) -> reqwest::Response {
    web.send(Method::PUT, path, Some(json!({ "value": value })))
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_secret_is_set_listed_by_name_replaced_and_deleted_and_never_shown() {
    let (server, _key) = with_key().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    let value = "s3cret-deploy-token-value";

    let res = put(&anna, "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN", value).await;
    assert_eq!(res.status(), StatusCode::OK);
    // Audited by name, never with the value.
    let request = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let audit = server.state.store.audit_by_request(&request).await.unwrap();
    assert_eq!(
        audit.iter().map(|e| e.action.as_str()).collect::<Vec<_>>(),
        ["secret.set"]
    );
    let recorded = format!("{:?}", audit[0]);
    assert!(recorded.contains("DEPLOY_TOKEN"), "{recorded}");
    assert!(
        !recorded.contains(value),
        "the value was audited: {recorded}"
    );
    let body = res.text().await.unwrap();
    assert!(!body.contains(value), "the value came back: {body}");
    let set: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(set["secret"]["name"], "DEPLOY_TOKEN");
    assert_eq!(set["secret"]["updated_by"], "anna");
    assert_eq!(set["replaced"], false);
    assert_eq!(set["warning"], Value::Null);

    let res = anna.get("/api/v1/repos/anna/app/secrets").await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.text().await.unwrap();
    assert!(!body.contains(value), "the value came back: {body}");
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["enabled"], true);
    let names: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["DEPLOY_TOKEN"]);

    // In the database: sealed, and only the server's key opens it.
    let r = server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let sealed = server
        .state
        .store
        .sealed_secrets(SecretScope::Repo, &r.id, &["DEPLOY_TOKEN".to_owned()])
        .await
        .unwrap();
    assert_eq!(sealed.len(), 1);
    for field in [&sealed[0].ciphertext, &sealed[0].data_key, &sealed[0].nonce] {
        assert!(!field.contains(value));
    }
    let keys = server.state.secret_keys.as_ref().unwrap();
    assert_eq!(
        keys.open(SecretScope::Repo, &r.id, &sealed[0])
            .unwrap()
            .as_slice(),
        value.as_bytes()
    );

    // Replaced, then deleted; deleting again finds nothing.
    let res = put(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "another-value",
    )
    .await;
    assert_eq!(res.json::<Value>().await.unwrap()["replaced"], true);
    let res = anna
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let request = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let audit = server.state.store.audit_by_request(&request).await.unwrap();
    assert_eq!(
        audit.iter().map(|e| e.action.as_str()).collect::<Vec<_>>(),
        ["secret.delete"]
    );
    let res = anna
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let list: Value = anna
        .get("/api/v1/repos/anna/app/secrets")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(list["items"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_account_keeps_secrets_of_its_own() {
    let (server, _key) = with_key().await;
    let anna = server.sign_up("anna").await;
    let res = put(&anna, "/api/v1/user/secrets/NPM_TOKEN", "npm-token-value").await;
    assert_eq!(res.status(), StatusCode::OK);
    let list: Value = anna.get("/api/v1/user/secrets").await.json().await.unwrap();
    assert_eq!(list["items"][0]["name"], "NPM_TOKEN");
    // Another account sees none of them.
    let bob = server.sign_up("bob").await;
    let list: Value = bob.get("/api/v1/user/secrets").await.json().await.unwrap();
    assert_eq!(list["items"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_repository_s_admins_from_a_browser_manage_its_secrets() {
    let (server, _key) = with_key().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    // Someone else: as if it did not exist.
    let bob = server.sign_up("bob").await;
    let res = bob.get("/api/v1/repos/anna/app/secrets").await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = put(&bob, "/api/v1/repos/anna/app/secrets/X_TOKEN", "value-1234").await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    // Anna's own token, with every permission: refused.
    let token: Value = anna
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "all", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write", "runs": "write" } }),
        )
        .await
        .json()
        .await
        .unwrap();
    let secret = token["secret"].as_str().unwrap();
    let res = reqwest::Client::new()
        .get(server.url("/api/v1/repos/anna/app/secrets"))
        .bearer_auth(secret)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "session_required"
    );
    let res = reqwest::Client::new()
        .put(server.url("/api/v1/repos/anna/app/secrets/X_TOKEN"))
        .bearer_auth(secret)
        .json(&json!({ "value": "value-1234" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn setting_and_deleting_need_step_up() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("secrets.key");
    std::fs::write(&key, [7u8; 32]).unwrap();
    let server = TestServer::builder()
        .configure(move |c| {
            c.secrets.master_key_file = Some(key);
            // No grace: a session must step up for every risky action.
            c.auth.step_up_grace_secs = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    let res = put(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "value-1234",
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "step_up_required"
    );
    // Listing needs none.
    let res = anna.get("/api/v1/repos/anna/app/secrets").await;
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn names_and_values_are_checked_and_a_short_value_is_warned_about() {
    let (server, _key) = with_key().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    for bad in ["deploy_token", "1TOKEN", "LORX_BASE"] {
        let res = put(
            &anna,
            &format!("/api/v1/repos/anna/app/secrets/{bad}"),
            "value-1234",
        )
        .await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let res = put(&anna, "/api/v1/repos/anna/app/secrets/EMPTY", "").await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let res = put(
        &anna,
        "/api/v1/repos/anna/app/secrets/HUGE",
        &"x".repeat(48 * 1024 + 1),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let res = put(&anna, "/api/v1/repos/anna/app/secrets/PIN", "123").await;
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = res.json().await.unwrap();
    assert!(
        body["warning"]
            .as_str()
            .unwrap()
            .contains("not hidden in logs")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_without_a_key_keeps_no_secrets_and_says_so() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    let list: Value = anna
        .get("/api/v1/repos/anna/app/secrets")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(list["enabled"], false);
    let res = put(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "value-1234",
    )
    .await;
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "secrets_unavailable"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_file_that_cannot_be_read_stops_the_server() {
    let config = lorx_server::config::SecretsConfig {
        master_key_file: Some("/nonexistent/lorx/secrets.key".into()),
        previous_key_files: Vec::new(),
    };
    let err = lorx_server::secrets::KeyRing::load(&config)
        .err()
        .expect("an unreadable key is an error");
    assert!(format!("{err:#}").contains("reading the secrets key"));
}

/// A repository purged takes its secrets with it: someone who deleted it to be rid of its
/// credentials is rid of them. Its owner's account secrets stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn purging_a_repository_deletes_its_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("secrets.key");
    std::fs::write(&key, hex::encode([5u8; 32])).unwrap();
    let server = TestServer::builder()
        .configure(move |c| {
            c.secrets.master_key_file = Some(key);
            c.repos.restore_days = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app").await;
    assert_eq!(
        put(
            &anna,
            "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
            "value-1234"
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        put(&anna, "/api/v1/user/secrets/NPM_TOKEN", "value-5678")
            .await
            .status(),
        StatusCode::OK
    );
    let id = server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap()
        .id;
    let res = anna
        .send(Method::DELETE, "/api/v1/repos/anna/app", None)
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        lorx_server::repos::purge_due(&server.state).await.unwrap(),
        1
    );
    let left = server
        .state
        .store
        .sealed_secrets(SecretScope::Repo, &id, &["DEPLOY_TOKEN".to_owned()])
        .await
        .unwrap();
    assert!(left.is_empty(), "a purged repository's secret was kept");
    let anna_id = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap()
        .id;
    let kept = server
        .state
        .store
        .sealed_secrets(SecretScope::Account, &anna_id, &["NPM_TOKEN".to_owned()])
        .await
        .unwrap();
    assert_eq!(kept.len(), 1);
}
