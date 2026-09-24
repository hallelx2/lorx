//! HAL-1495: live events. A push from a terminal reaches an open stream within a second;
//! a stream that reconnects with `Last-Event-ID` gets everything it missed, in order; topics
//! are authorised like reads, and a stream ends when its access does. Runs on SQLite, and on
//! Postgres when LORX_TEST_PG_URL is set.

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

/// One server-sent event.
#[derive(Debug, Clone)]
struct Sse {
    id: Option<String>,
    event: String,
    data: Value,
}

/// Reads server-sent events from a response as they arrive.
struct Reader {
    body: std::pin::Pin<Box<dyn futures_util::Stream<Item = reqwest::Result<Vec<u8>>> + Send>>,
    buf: String,
}

impl Reader {
    fn new(res: reqwest::Response) -> Self {
        Self {
            body: Box::pin(res.bytes_stream().map(|r| r.map(|b| b.to_vec()))),
            buf: String::new(),
        }
    }

    /// The next event (keep-alive comments skipped), or `None` when the stream ends or
    /// nothing arrives in time.
    async fn next(&mut self, within: Duration) -> Option<Sse> {
        let deadline = Instant::now() + within;
        loop {
            if let Some(end) = self.buf.find("\n\n") {
                let block: String = self.buf.drain(..end + 2).collect();
                let mut ev = Sse {
                    id: None,
                    event: "message".into(),
                    data: Value::Null,
                };
                let mut data = String::new();
                for line in block.lines() {
                    if let Some(v) = line.strip_prefix("id:") {
                        ev.id = Some(v.trim().to_owned());
                    } else if let Some(v) = line.strip_prefix("event:") {
                        ev.event = v.trim().to_owned();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v.trim_start());
                    }
                }
                if data.is_empty() {
                    continue; // a keep-alive
                }
                ev.data = serde_json::from_str(&data).unwrap_or(Value::String(data));
                return Some(ev);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            match tokio::time::timeout(left, self.body.next()).await {
                Ok(Some(Ok(chunk))) => self.buf.push_str(&String::from_utf8_lossy(&chunk)),
                _ => return None,
            }
        }
    }

    /// The next event named `kind`, skipping others.
    async fn next_of(&mut self, kind: &str, within: Duration) -> Option<Sse> {
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let ev = self.next(left).await?;
            if ev.event == kind {
                return Some(ev);
            }
        }
    }
}

async fn open_stream(
    server: &TestServer,
    web: Option<&WebClient>,
    topics: &str,
    last: Option<&str>,
) -> reqwest::Response {
    let url = server.url(&format!("/api/v1/events?topics={}", urlencode(topics)));
    let mut req = match web {
        Some(w) => w.http_client().get(url),
        None => reqwest::Client::new().get(url),
    };
    req = req.header("accept", "text/event-stream");
    if let Some(id) = last {
        req = req.header("last-event-id", id);
    }
    req.send().await.unwrap()
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
    secret: String,
}

async fn fixture(configure: impl FnOnce(&mut lorx_server::Config) + Send + 'static) -> Fixture {
    require_git();
    let server = TestServer::builder().configure(configure).start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "public", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write", "change_requests": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{secret}@"), 1)
        + "/anna/app.git";
    Git::new(server.scratch()).run(&["clone", "-q", &url, "work"]);
    let work = Git::new(server.scratch().join("work"));
    Fixture {
        server,
        anna,
        work,
        secret,
    }
}

fn push(work: &Git, file: &str) -> String {
    std::fs::write(work.dir().join(file), file).unwrap();
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", file]);
    work.run(&["push", "-q", "origin", "HEAD"]);
    work.run(&["rev-parse", "HEAD"])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_from_the_terminal_reaches_an_open_stream_within_a_second() {
    let f = fixture(|_| {}).await;
    let res = open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await;
    assert_eq!(res.status(), 200);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let mut stream = Reader::new(res);
    let ready = stream.next(Duration::from_secs(5)).await.expect("ready");
    assert_eq!(ready.event, "ready");
    assert_eq!(ready.data["topics"], json!(["repo:anna/app"]));

    let sha = push(&f.work, "live.txt");
    // From the moment `git push` returns.
    let pushed_at = Instant::now();
    let ev = stream
        .next_of("push", Duration::from_secs(5))
        .await
        .expect("the push arrives");
    let took = pushed_at.elapsed();
    assert_eq!(ev.data["repo"], "anna/app");
    assert_eq!(ev.data["change"], "updated");
    assert_eq!(ev.data["event"]["after"], sha.as_str());
    assert_eq!(ev.data["event"]["pusher"], "anna");
    assert_eq!(ev.id.as_deref(), Some(ev.data["seq"].to_string().as_str()));
    assert!(took < Duration::from_secs(1), "{took:?}");

    // A branch made and deleted says so.
    f.work
        .run(&["push", "-q", "origin", "HEAD:refs/heads/topic"]);
    let ev = stream
        .next_of("push", Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(ev.data["change"], "created");
    f.work.run(&["push", "-q", "origin", ":topic"]);
    let ev = stream
        .next_of("push", Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(ev.data["change"], "deleted");

    // Anonymous readers of a public repository see it too.
    let anon = open_stream(&f.server, None, "repo:anna/app", None).await;
    assert_eq!(anon.status(), 200);
    let mut anon = Reader::new(anon);
    anon.next(Duration::from_secs(5)).await.expect("ready");
    push(&f.work, "anon.txt");
    assert!(anon.next_of("push", Duration::from_secs(5)).await.is_some());
    let _ = &f.secret;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reconnecting_stream_gets_everything_it_missed_in_order() {
    let f = fixture(|_| {}).await;
    let mut stream =
        Reader::new(open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    push(&f.work, "one.txt");
    let first = stream
        .next_of("push", Duration::from_secs(5))
        .await
        .unwrap();
    let last_id = first.id.clone().unwrap();
    drop(stream);

    // Missed while away.
    let two = push(&f.work, "two.txt");
    let three = push(&f.work, "three.txt");
    let mut back =
        Reader::new(open_stream(&f.server, Some(&f.anna), "repo:anna/app", Some(&last_id)).await);
    let ready = back.next(Duration::from_secs(5)).await.unwrap();
    assert_eq!(ready.data["after"].to_string(), last_id);
    let a = back.next_of("push", Duration::from_secs(5)).await.unwrap();
    let b = back.next_of("push", Duration::from_secs(5)).await.unwrap();
    assert_eq!(a.data["event"]["after"], two.as_str());
    assert_eq!(b.data["event"]["after"], three.as_str());
    assert!(a.data["seq"].as_i64() < b.data["seq"].as_i64(), "in order");
    // And then live, with nothing repeated.
    let four = push(&f.work, "four.txt");
    let c = back.next_of("push", Duration::from_secs(5)).await.unwrap();
    assert_eq!(c.data["event"]["after"], four.as_str());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_request_topic_carries_only_that_request() {
    let f = fixture(|_| {}).await;
    f.work.run(&["switch", "-qc", "one"]);
    push(&f.work, "one.txt");
    f.work.run(&["switch", "-q", "main"]);
    f.work.run(&["switch", "-qc", "two"]);
    push(&f.work, "two.txt");
    for head in ["one", "two"] {
        let res = f
            .anna
            .post(
                "/api/v1/repos/anna/app/crs",
                json!({ "head": head, "title": head }),
            )
            .await;
        assert_eq!(res.status(), 201);
    }
    let mut stream =
        Reader::new(open_stream(&f.server, Some(&f.anna), "cr:anna/app#1", None).await);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    // A push to #2's head: nothing for #1.
    push(&f.work, "two-more.txt");
    // A push to #1's head: its update.
    f.work.run(&["switch", "-q", "one"]);
    push(&f.work, "one-more.txt");
    let ev = stream
        .next_of("change_request_updated", Duration::from_secs(10))
        .await
        .expect("#1's update");
    assert_eq!(ev.data["event"]["number"], 1);
    assert!(
        stream
            .next_of("change_request_updated", Duration::from_millis(700))
            .await
            .is_none(),
        "nothing about #2"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn topics_are_authorised_like_reads() {
    let f = fixture(|_| {}).await;
    let bob = f.server.sign_up("bob").await;
    let res = f
        .anna
        .post(
            "/api/v1/repos",
            json!({ "name": "secret", "visibility": "private", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    // Someone else's private repository is not found, like one that does not exist.
    let hidden = open_stream(&f.server, Some(&bob), "repo:anna/secret", None).await;
    let missing = open_stream(&f.server, Some(&bob), "repo:anna/nothing", None).await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let strip = |mut v: Value| {
        v["error"]["request_id"] = Value::Null;
        v
    };
    assert_eq!(
        strip(hidden.json().await.unwrap()),
        strip(missing.json().await.unwrap()),
        "a private repository answers exactly like a missing one"
    );
    // Its owner may.
    let own = open_stream(&f.server, Some(&f.anna), "repo:anna/secret", None).await;
    assert_eq!(own.status(), 200);
    // Nonsense and a change request that does not exist.
    for (topics, status) in [
        ("", StatusCode::UNPROCESSABLE_ENTITY),
        ("anna/app", StatusCode::UNPROCESSABLE_ENTITY),
        ("repo:anna", StatusCode::UNPROCESSABLE_ENTITY),
        ("cr:anna/app#x", StatusCode::UNPROCESSABLE_ENTITY),
        ("cr:anna/app#9", StatusCode::NOT_FOUND),
    ] {
        let res = open_stream(&f.server, Some(&f.anna), topics, None).await;
        assert_eq!(res.status(), status, "{topics:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stream_ends_when_its_access_does() {
    let f = fixture(|c| c.live.recheck_secs = 1).await;
    // Through a token: revoked, and the stream says so and ends.
    let tokens: Value = f
        .anna
        .get("/api/v1/user/tokens")
        .await
        .json()
        .await
        .unwrap();
    let id = tokens["items"][0]["id"].as_str().unwrap().to_owned();
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/events?topics=repo%3Aanna%2Fapp"))
        .bearer_auth(&f.secret)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let mut stream = Reader::new(res);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    let res = f
        .anna
        .send(Method::DELETE, &format!("/api/v1/user/tokens/{id}"), None)
        .await;
    assert!(res.status().is_success());
    let ev = stream
        .next_of("revoked", Duration::from_secs(5))
        .await
        .expect("told its access is gone");
    assert!(ev.data["message"].is_string());
    assert!(
        stream.next(Duration::from_secs(3)).await.is_none(),
        "and the stream ends"
    );

    // Through a session: signed out, the same.
    let mut stream =
        Reader::new(open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    let res = f.anna.post("/api/v1/auth/signout", json!({})).await;
    assert!(res.status().is_success(), "{}", res.status());
    assert!(
        stream
            .next_of("revoked", Duration::from_secs(5))
            .await
            .is_some()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_client_cannot_hold_every_stream() {
    let f = fixture(|c| c.live.max_streams_per_client = 3).await;
    let mut open = Vec::new();
    for _ in 0..3 {
        let res = open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await;
        assert_eq!(res.status(), 200);
        open.push(res);
    }
    let res = open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    // A closed stream frees its place.
    drop(open.pop());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let res = open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await;
        if res.status() == 200 {
            break;
        }
        assert!(Instant::now() < deadline, "the slot is never freed");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_with_open_streams_still_stops() {
    let f = fixture(|_| {}).await;
    let mut stream =
        Reader::new(open_stream(&f.server, Some(&f.anna), "repo:anna/app", None).await);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    let Fixture { server, .. } = f;
    tokio::time::timeout(Duration::from_secs(10), server.stop())
        .await
        .expect("the stop does not wait on an open stream");
    assert!(
        stream.next(Duration::from_secs(3)).await.is_none(),
        "the stream ended"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_event_needs_access_to_its_own_part_of_the_repository() {
    let f = fixture(|_| {}).await;
    let res = f
        .anna
        .post(
            "/api/v1/repos",
            json!({ "name": "secret", "visibility": "private", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    // A token for code only.
    let res = f
        .anna
        .post("/api/v1/user/tokens", json!({ "name": "code", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let code_only = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = f
        .server
        .base_url()
        .replacen("http://", &format!("http://x-token:{}@", f.secret), 1)
        + "/anna/secret.git";
    Git::new(f.server.scratch()).run(&["clone", "-q", &url, "secret"]);
    let work = Git::new(f.server.scratch().join("secret"));
    let res = reqwest::Client::new()
        .get(f.server.url("/api/v1/events?topics=repo%3Aanna%2Fsecret"))
        .bearer_auth(&code_only)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let mut stream = Reader::new(res);
    stream.next(Duration::from_secs(5)).await.expect("ready");
    // A branch and a change request on it.
    work.run(&["switch", "-qc", "topic"]);
    push(&work, "t.txt");
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/secret/crs",
            json!({ "head": "topic", "title": "t" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    push(&work, "t2.txt");
    // Pushes reach it; the change request events do not.
    let mut kinds = Vec::new();
    while let Some(ev) = stream.next(Duration::from_millis(1500)).await {
        kinds.push(ev.event);
    }
    assert!(kinds.contains(&"push".to_owned()), "{kinds:?}");
    assert!(
        !kinds.iter().any(|k| k.starts_with("change_request")),
        "{kinds:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_id_the_outbox_cannot_replay_is_reset_not_silenced() {
    let f = fixture(|_| {}).await;
    let res = open_stream(&f.server, Some(&f.anna), "repo:anna/app", Some("-1")).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let mut stream = Reader::new(
        open_stream(&f.server, Some(&f.anna), "repo:anna/app", Some("999999999")).await,
    );
    stream.next(Duration::from_secs(5)).await.expect("ready");
    let reset = stream.next(Duration::from_secs(5)).await.expect("reset");
    assert_eq!(reset.event, "reset");
    assert_eq!(reset.data["reason"], "ahead");
    // And then live, from now.
    let sha = push(&f.work, "after-reset.txt");
    let ev = stream
        .next_of("push", Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(ev.data["event"]["after"], sha.as_str());
}
