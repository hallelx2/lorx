//! Timing: an attacker must not tell registered accounts from free ones by how long answers
//! take. These live in their own test binary, and take turns through [`ONE_AT_A_TIME`], so
//! nothing else hashes passwords alongside a measurement. Each request comes from its own
//! proxy-forwarded address so the per-IP limits allow enough samples for a stable median.

use std::time::{Duration, Instant};

use lorx_testkit::{TEST_PASSWORD, TestServer, WebClient};
use serde_json::{Value, json};

const SAMPLES: usize = 15;

/// The two tests measure one after the other, never at the same time.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const MAX_RATIO: f64 = 1.5;

fn median(mut v: Vec<Duration>) -> f64 {
    v.sort();
    v[v.len() / 2].as_secs_f64()
}

fn from(i: usize) -> Vec<(&'static str, String)> {
    vec![("x-forwarded-for", format!("198.51.100.{}", i % 250 + 1))]
}

/// Status, body without the request id, and how long the answer took.
async fn post_timed(
    web: &WebClient,
    path: &str,
    body: Value,
    ip: usize,
) -> (reqwest::StatusCode, Value, Duration) {
    let started = Instant::now();
    let res = web.post_with(path, body, &from(ip)).await;
    let elapsed = started.elapsed();
    let status = res.status();
    let mut body: Value = res.json().await.unwrap_or(Value::Null);
    if let Some(e) = body.get_mut("error").and_then(Value::as_object_mut) {
        e.remove("request_id");
    }
    (status, body, elapsed)
}

#[tokio::test]
async fn unknown_accounts_and_wrong_passwords_take_as_long() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    server.sign_up("anna").await;
    let web = server.web();
    let (mut unknown, mut wrong) = (Vec::new(), Vec::new());
    for i in 0..SAMPLES {
        let (a, ba, ta) = post_timed(&web, "/api/v1/auth/signin", json!({ "username_or_email": format!("ghost{i}@lorx.test"), "password": TEST_PASSWORD }), 2 * i).await;
        // A different name each time stays under the per-name lockout.
        let (b, bb, tb) = post_timed(&web, "/api/v1/auth/signin", json!({ "username_or_email": if i % 2 == 0 { "anna" } else { "anna@lorx.test" }, "password": format!("wrong {i}") }), 2 * i + 1).await;
        assert_eq!((a.as_u16(), b.as_u16()), (401, 401), "sample {i}");
        assert_eq!(ba, bb, "the same answer, word for word");
        unknown.push(ta);
        wrong.push(tb);
    }
    let (u, w) = (median(unknown), median(wrong));
    assert!(
        u.max(w) / u.min(w) < MAX_RATIO,
        "median unknown {u:.3}s vs wrong password {w:.3}s"
    );
}

#[tokio::test]
async fn sign_up_takes_as_long_for_a_registered_address_as_for_a_free_one() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let server = TestServer::builder()
        .configure(|c| c.auth.proxy_hops = 1)
        .start()
        .await;
    server.sign_up("anna").await;
    let (mut taken, mut free) = (Vec::new(), Vec::new());
    for i in 0..SAMPLES {
        let body = |name: String, email: String| {
            json!({ "kind": "personal", "name": "N", "username": name, "email": email,
                    "password": TEST_PASSWORD, "plan": "self", "accept_terms": true })
        };
        let (a, _, ta) = post_timed(
            &server.web(),
            "/api/v1/auth/signup",
            body(format!("a{i}"), "anna@lorx.test".into()),
            2 * i,
        )
        .await;
        let (b, _, tb) = post_timed(
            &server.web(),
            "/api/v1/auth/signup",
            body(format!("b{i}"), format!("free{i}@lorx.test")),
            2 * i + 1,
        )
        .await;
        assert_eq!((a.as_u16(), b.as_u16()), (202, 202));
        taken.push(ta);
        free.push(tb);
    }
    let (a, b) = (median(taken), median(free));
    assert!(
        a.max(b) / a.min(b) < MAX_RATIO,
        "median registered {a:.3}s vs free {b:.3}s"
    );
}
