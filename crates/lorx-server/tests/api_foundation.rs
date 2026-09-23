//! HAL-1473: one error shape, request ids everywhere, panics contained, health that means it.

use std::time::Duration;

use axum::{Router, routing::get};
use lorx_server::AppState;
use lorx_testkit::TestServer;
use serde_json::Value;

fn is_request_id(s: &str) -> bool {
    s.len() == 16
        && s.starts_with("req_")
        && s[4..]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[tokio::test]
async fn health_reports_database_storage_and_a_stable_instance() {
    let server = TestServer::start().await;
    let http = server.http();
    let a: Value = http
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(a["status"], "ok");
    assert_eq!(a["database"]["status"], "ok");
    assert_eq!(a["database"]["backend"], server.backend().as_str());
    assert_eq!(a["storage"]["status"], "ok");
    let b: Value = http
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(a["instance_id"].as_str().is_some_and(|s| s.len() == 26));
    assert_eq!(
        a["instance_id"], b["instance_id"],
        "instance id is created once"
    );
}

#[tokio::test]
async fn every_response_carries_a_request_id() {
    let server = TestServer::start().await;
    let res = server
        .http()
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap();
    let id = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    assert!(is_request_id(&id), "{id}");
    let other = server
        .http()
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap();
    assert_ne!(other.headers()["x-request-id"].to_str().unwrap(), id);
}

#[tokio::test]
async fn unknown_routes_get_the_json_error_not_html() {
    let server = TestServer::start().await;
    let res = server
        .http()
        .get(server.url("/api/v1/nope"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    let header = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "not_found");
    assert_eq!(body["error"]["message"], "No route for GET /api/v1/nope.");
    assert_eq!(body["error"]["request_id"], header, "body and header agree");
}

#[tokio::test]
async fn wrong_method_is_a_json_405() {
    let server = TestServer::start().await;
    let res = server
        .http()
        .delete(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 405);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "method_not_allowed");
}

#[tokio::test]
async fn me_is_401_until_accounts_exist() {
    let server = TestServer::start().await;
    let res = server
        .http()
        .get(server.url("/api/v1/me"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unauthenticated");
}

#[tokio::test]
async fn a_panicking_handler_returns_500_and_the_server_keeps_serving() {
    async fn boom() -> &'static str {
        panic!("kaboom")
    }
    let routes: Router<AppState> = Router::new().route("/boom", get(boom));
    let server = TestServer::builder().routes(routes).start().await;
    let res = server.http().get(server.url("/boom")).send().await.unwrap();
    assert_eq!(res.status(), 500);
    let header = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "internal");
    assert_eq!(body["error"]["request_id"], header);
    assert!(
        !body.to_string().contains("kaboom"),
        "the cause is logged, never returned"
    );
    let health = server
        .http()
        .get(server.url("/api/v1/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
}

#[tokio::test]
async fn slow_api_requests_are_stopped_with_a_json_504_and_other_routes_are_not() {
    async fn slow() -> &'static str {
        tokio::time::sleep(Duration::from_millis(600)).await;
        "late"
    }
    let server = TestServer::builder()
        .request_timeout_ms(100)
        .api_routes(Router::new().route("/slow", get(slow)))
        .routes(Router::new().route("/slow-outside", get(slow)))
        .start()
        .await;

    let res = server
        .http()
        .get(server.url("/api/v1/slow"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 504);
    let header = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "request_timeout");
    assert_eq!(body["error"]["request_id"], header);

    // Outside /api/v1 (where git transfers and streams will live) nothing is cut off.
    let res = server
        .http()
        .get(server.url("/slow-outside"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.text().await.unwrap(), "late");
}

#[tokio::test]
async fn the_served_openapi_document_is_the_generated_one() {
    let server = TestServer::start().await;
    let served: Value = server
        .http()
        .get(server.url("/api/v1/openapi.json"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let generated: Value = serde_json::from_str(&lorx_server::openapi::document_json()).unwrap();
    assert_eq!(served, generated);
    assert!(served["paths"]["/api/v1/health"]["get"].is_object());
    assert!(served["paths"]["/api/v1/me"]["get"]["responses"]["401"].is_object());
}

#[tokio::test]
async fn concurrent_health_checks_do_not_trip_over_each_other() {
    let server = TestServer::start().await;
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..32 {
        let (http, url) = (server.http(), server.url("/api/v1/health"));
        tasks.spawn(async move { http.get(url).send().await.unwrap().status() });
    }
    while let Some(status) = tasks.join_next().await {
        assert_eq!(status.unwrap(), 200);
    }
}
