//! HAL-2178: runs and jobs report every change of state as an outbox event, written in the same
//! transaction as the change: a run created, jobs queued, started and finished, the run's
//! status. Nothing is reported for a change that did not happen. The events reach live streams
//! on `repo:` and `run:` topics, for readers of the repository's runs only.

use std::time::{Duration, Instant};

use chrono::Utc;
use futures_util::StreamExt;
use lorx_db::{JobStatus, Store};
use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

async fn fixture() -> Fixture {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join("app"));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + "/anna/app.git";
    work.run(&["remote", "add", "origin", &url]);
    Fixture { server, anna, work }
}

impl Fixture {
    fn store(&self) -> &Store {
        &self.server.state.store
    }

    fn push(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let p = self.work.dir().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        self.work.run(&["add", "-A"]);
        self.work.run(&["commit", "-qm", "change"]);
        self.work.run(&["push", "-q", "origin", "HEAD:main"]);
    }

    /// Waits for run `n` (runs start off the outbox, a moment after a push).
    async fn run(&self, n: i64) -> lorx_db::Run {
        let repo = self.repo_id().await;
        for _ in 0..100 {
            if let Some(r) = self.store().run_by_number(&repo, n).await.unwrap() {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("run {n} never started");
    }

    async fn repo_id(&self) -> String {
        self.store()
            .repo_by_slug("anna", "app")
            .await
            .unwrap()
            .unwrap()
            .id
    }

    /// A runner on anna's account, registered as `name`.
    async fn runner(&self, name: &str) -> String {
        let store = self.store();
        let anna = store.user_by_username("anna").await.unwrap().unwrap();
        let token = lorx_db::new_id();
        store
            .create_runner_registration(
                &lorx_db::RunnerScope::Account {
                    owner_id: anna.id.clone(),
                },
                &anna.id,
                &token,
                Utc::now() + chrono::Duration::hours(1),
            )
            .await
            .unwrap();
        store
            .redeem_runner_registration(
                &token,
                lorx_db::NewRunner {
                    name: name.to_owned(),
                    labels: vec!["linux".into()],
                    os: "linux".into(),
                    arch: "x64".into(),
                    version: "test".into(),
                    credential_hash: lorx_db::new_id(),
                },
            )
            .await
            .unwrap()
            .expect("registered")
            .id
    }

    async fn lease(&self, runner: &str, lease_for: chrono::Duration) -> Option<lorx_db::Leased> {
        let repo = self.repo_id().await;
        self.store()
            .lease_job(
                runner,
                &["linux".to_owned()],
                &[repo],
                lease_for,
                &lorx_db::new_id(),
            )
            .await
            .unwrap()
    }

    /// The run and job events in the outbox after `seq`, as `kind key/status/attempt` lines.
    async fn run_events_after(&self, seq: i64) -> Vec<String> {
        self.store()
            .events_after(seq, 1000)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.kind.starts_with("run_") || e.kind.starts_with("job_"))
            .map(|e| describe(&e.kind, &serde_json::from_str(&e.payload).unwrap()))
            .collect()
    }
}

fn describe(kind: &str, e: &Value) -> String {
    let n = e["number"].as_u64().unwrap();
    match kind {
        "run_created" | "run_updated" => format!("{kind} #{n} {}", e["status"].as_str().unwrap()),
        "job_queued" => format!(
            "job_queued #{n} {} attempt {}",
            e["key"].as_str().unwrap(),
            e["attempt"]
        ),
        "job_started" => format!(
            "job_started #{n} {} attempt {}",
            e["key"].as_str().unwrap(),
            e["attempt"]
        ),
        "job_finished" => format!(
            "job_finished #{n} {} {}",
            e["key"].as_str().unwrap(),
            e["status"].as_str().unwrap()
        ),
        _ => unreachable!("{kind}"),
    }
}

const TWO_LEVELS: &str = "\
build: echo build
test:
  needs: [build]
  run: echo test
";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_reports_each_step_from_created_to_passed_in_order() {
    let f = fixture().await;
    let from = f.store().latest_event_seq().await.unwrap();
    f.push(&[(".lorx/actions/ci.yml", TWO_LEVELS)]);
    f.run(1).await;
    let r = f.runner("r1").await;

    let build = f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
    assert_eq!(build.job.key, "build");
    assert!(
        f.store()
            .finish_job(&build.job.id, &r, JobStatus::Passed, "{}")
            .await
            .unwrap()
    );
    let test = f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
    assert_eq!(test.job.key, "test");
    assert!(
        f.store()
            .finish_job(&test.job.id, &r, JobStatus::Passed, "{}")
            .await
            .unwrap()
    );

    assert_eq!(
        f.run_events_after(from).await,
        [
            "run_created #1 queued",
            "job_queued #1 build attempt 1",
            "job_started #1 build attempt 1",
            "run_updated #1 running",
            "job_finished #1 build passed",
            "job_queued #1 test attempt 1",
            "job_started #1 test attempt 1",
            "job_finished #1 test passed",
            "run_updated #1 passed",
        ]
    );

    // Each event names its run, job and repository, and the repository is the outbox row's.
    let rows = f.store().events_after(from, 1000).await.unwrap();
    let started = rows.iter().find(|e| e.kind == "job_started").unwrap();
    assert_eq!(started.repo_id.as_deref(), Some(f.repo_id().await.as_str()));
    let payload: Value = serde_json::from_str(&started.payload).unwrap();
    assert_eq!(payload["repo"], json!({ "owner": "anna", "name": "app" }));
    assert_eq!(payload["run"], build.run.id.as_str());
    assert_eq!(payload["job"], build.job.id.as_str());
    assert_eq!(payload["runner"], r.as_str());
    let created: Value = serde_json::from_str(
        &rows
            .iter()
            .find(|e| e.kind == "run_created")
            .unwrap()
            .payload,
    )
    .unwrap();
    assert_eq!(created["workflow"], "ci");
    assert_eq!(created["trigger"], "push");
    assert_eq!(created["branch"], "main");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_lease_queues_the_job_again_and_a_cancel_says_what_it_stopped() {
    let f = fixture().await;
    f.push(&[(".lorx/actions/ci.yml", TWO_LEVELS)]);
    f.run(1).await;
    let r = f.runner("r1").await;

    // The runner stops answering: its job goes back to the queue as the next attempt, and the
    // run, with nothing running, is queued again. (Read from before the lease: the server's own
    // reaper may requeue it first, and the events are the same either way.)
    let from = f.store().latest_event_seq().await.unwrap();
    let lost = f
        .lease(&r, chrono::Duration::milliseconds(-1))
        .await
        .unwrap();
    f.store().requeue_expired(Utc::now()).await.unwrap();
    assert_eq!(
        f.run_events_after(from).await,
        [
            "job_started #1 build attempt 1",
            "run_updated #1 running",
            "job_queued #1 build attempt 2",
            "run_updated #1 queued",
        ]
    );
    assert_eq!(lost.job.attempt, 1);

    // Cancelled while running: the running job and the one still waiting are both reported.
    f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
    let from = f.store().latest_event_seq().await.unwrap();
    let status = f.store().cancel_run(&lost.run.id).await.unwrap();
    assert_eq!(status, "cancelled");
    assert_eq!(
        f.run_events_after(from).await,
        [
            "job_finished #1 build cancelled",
            "job_finished #1 test cancelled",
            "run_updated #1 cancelled",
        ]
    );

    // A re-run starts over: queued again from the first attempt.
    let from = f.store().latest_event_seq().await.unwrap();
    f.store().rerun(&lost.run.id, false).await.unwrap();
    assert_eq!(
        f.run_events_after(from).await,
        ["job_queued #1 build attempt 1", "run_updated #1 queued"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_that_does_not_happen_reports_nothing() {
    let f = fixture().await;
    f.push(&[(".lorx/actions/ci.yml", "only: echo\n")]);
    f.run(1).await;
    let r = f.runner("r1").await;
    let other = f.runner("r2").await;
    let before_lease = f.store().latest_event_seq().await.unwrap();
    let leased = f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
    // The lease itself is a change, and is reported: what follows is not.
    assert_eq!(
        f.run_events_after(before_lease).await,
        ["job_started #1 only attempt 1", "run_updated #1 running"]
    );
    let from = f.store().latest_event_seq().await.unwrap();

    // Another runner finishing a job it does not hold changes nothing.
    assert!(
        !f.store()
            .finish_job(&leased.job.id, &other, JobStatus::Passed, "{}")
            .await
            .unwrap()
    );
    // Heartbeats, a sweep with nothing expired, a lease with nothing queued, and logs are not
    // changes of state.
    assert!(
        f.store()
            .heartbeat_job(&leased.job.id, &r, chrono::Duration::seconds(60))
            .await
            .unwrap()
    );
    f.store().requeue_expired(Utc::now()).await.unwrap();
    assert!(
        f.lease(&other, chrono::Duration::seconds(60))
            .await
            .is_none()
    );
    f.store()
        .append_log(&leased.job.id, &["a line".into()])
        .await
        .unwrap();

    assert_eq!(f.store().latest_event_seq().await.unwrap(), from);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_topic_carries_only_that_run_and_only_to_readers_of_runs() {
    let f = fixture().await;
    f.push(&[(".lorx/actions/ci.yml", "only: echo\n")]);
    let one = f.run(1).await;
    f.push(&[("again.txt", "again\n")]);
    // A push that changes nothing a workflow cares about still runs: no `paths` on `only`.
    let two = f.run(2).await;
    let r = f.runner("r1").await;

    let mut run_one = Reader::new(open_stream(&f.server, &f.anna, "run:anna/app#1").await);
    run_one.next(Duration::from_secs(5)).await.expect("ready");
    let mut repo = Reader::new(open_stream(&f.server, &f.anna, "repo:anna/app").await);
    repo.next(Duration::from_secs(5)).await.expect("ready");

    // Run #1's job first (the oldest queued), then #2's.
    for expected in [&one, &two] {
        let leased = f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
        assert_eq!(leased.run.id, expected.id);
        f.store()
            .finish_job(&leased.job.id, &r, JobStatus::Passed, "{}")
            .await
            .unwrap();
    }

    let started = Instant::now();
    let mut on_one = Vec::new();
    while let Some(ev) = run_one.next(Duration::from_millis(800)).await {
        assert_eq!(ev.data["event"]["number"], 1, "{ev:?}");
        on_one.push(ev.event);
    }
    assert_eq!(
        on_one,
        ["job_started", "run_updated", "job_finished", "run_updated"]
    );
    assert!(started.elapsed() < Duration::from_secs(5));

    let mut on_repo = Vec::new();
    while let Some(ev) = repo.next(Duration::from_millis(800)).await {
        on_repo.push(format!("{} #{}", ev.event, ev.data["event"]["number"]));
    }
    assert_eq!(on_repo.iter().filter(|e| e.ends_with("#1")).count(), 4);
    assert_eq!(on_repo.iter().filter(|e| e.ends_with("#2")).count(), 4);

    // A run that does not exist, and a malformed run topic.
    assert_eq!(
        open_stream(&f.server, &f.anna, "run:anna/app#9")
            .await
            .status(),
        404
    );
    assert_eq!(
        open_stream(&f.server, &f.anna, "run:anna/app#x")
            .await
            .status(),
        422
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_events_need_access_to_runs() {
    let f = fixture().await;
    // A token that reads code but not runs.
    let res = f
        .anna
        .post("/api/v1/user/tokens", json!({ "name": "code", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "read" } }))
        .await;
    let code_only = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let stream = |topics: &str| {
        reqwest::Client::new()
            .get(
                f.server
                    .url(&format!("/api/v1/events?topics={}", urlencode(topics))),
            )
            .bearer_auth(&code_only)
            .send()
    };
    let res = stream("repo:anna/app").await.unwrap();
    assert_eq!(res.status(), 200);
    let mut repo = Reader::new(res);
    repo.next(Duration::from_secs(5)).await.expect("ready");
    // Anna, who reads runs, on the same topic: the events are there to be withheld.
    let mut full = Reader::new(open_stream(&f.server, &f.anna, "repo:anna/app").await);
    full.next(Duration::from_secs(5)).await.expect("ready");

    f.push(&[(".lorx/actions/ci.yml", "only: echo\n")]);
    f.run(1).await;

    let mut seen = Vec::new();
    while let Some(ev) = full.next(Duration::from_millis(1500)).await {
        seen.push(ev.event);
    }
    assert!(seen.contains(&"run_created".to_owned()), "{seen:?}");
    assert!(seen.contains(&"job_queued".to_owned()), "{seen:?}");

    // The code-only token sees the push, and none of the run's events.
    let mut kinds = Vec::new();
    while let Some(ev) = repo.next(Duration::from_millis(1500)).await {
        kinds.push(ev.event);
    }
    assert!(kinds.contains(&"push".to_owned()), "{kinds:?}");
    assert!(
        !kinds
            .iter()
            .any(|k| k.starts_with("run_") || k.starts_with("job_")),
        "{kinds:?}"
    );
    // And it cannot open the run's own topic: it can see the repository, so it is refused
    // (403), as any read of runs through it would be.
    assert_eq!(stream("run:anna/app#1").await.unwrap().status(), 403);
}

/// The outbox wakes subscribers in this process the moment a run's change commits, not at the
/// bus's next poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_committed_job_change_wakes_a_subscriber_at_once() {
    let f = fixture().await;
    f.push(&[(".lorx/actions/ci.yml", "only: echo\n")]);
    f.run(1).await;
    let r = f.runner("r1").await;
    let mut sub = f
        .server
        .state
        .events
        .tail(f.store().latest_event_seq().await.unwrap())
        .await
        .unwrap();
    // The bus polls every 2 s; ten leases each seen well inside that show the wake-up works.
    let mut worst = Duration::ZERO;
    for _ in 0..10 {
        let leased = f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
        let at = Instant::now();
        f.store().cancel_run(&leased.run.id).await.unwrap();
        loop {
            let d = tokio::time::timeout(Duration::from_secs(5), sub.next())
                .await
                .expect("delivered")
                .unwrap();
            // This cancel's own report, not the previous re-run's.
            if let lorx_core::Event::RunUpdated { status, .. } = &d.event
                && status == "cancelled"
            {
                break;
            }
        }
        worst = worst.max(at.elapsed());
        f.store().rerun(&leased.run.id, false).await.unwrap();
    }
    assert!(worst < Duration::from_millis(500), "worst {worst:?}");
}

/// A second bus on the same store is woken too, not left to its poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_bus_on_a_store_is_woken() {
    use lorx_server::events::EventBus;
    let f = fixture().await;
    f.push(&[(".lorx/actions/ci.yml", "only: echo\n")]);
    f.run(1).await;
    let r = f.runner("r1").await;
    let second = lorx_server::events::DbEventBus::new(f.store().clone());
    let from = f.store().latest_event_seq().await.unwrap();
    // Both subscribers already waiting (and past their first look) when the change commits: only
    // a wake-up, not their 2 s poll, can deliver it in time.
    let waiting = |mut sub: Box<dyn lorx_server::events::Subscription>| {
        tokio::spawn(async move {
            let d = sub.next().await.unwrap();
            (Instant::now(), d.event.kind().to_owned())
        })
    };
    let first = waiting(f.server.state.events.tail(from).await.unwrap());
    let second = waiting(second.tail(from).await.unwrap());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let at = Instant::now();
    f.lease(&r, chrono::Duration::seconds(60)).await.unwrap();
    for task in [first, second] {
        let (got, kind) = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("delivered")
            .unwrap();
        assert_eq!(kind, "job_started");
        let took = got.duration_since(at);
        assert!(took < Duration::from_millis(500), "{took:?}");
    }
}

// ---- server-sent events ----------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Sse {
    event: String,
    data: Value,
}

struct Reader {
    body: std::pin::Pin<Box<dyn futures_util::Stream<Item = reqwest::Result<Vec<u8>>> + Send>>,
    buf: String,
}

impl Reader {
    fn new(res: reqwest::Response) -> Self {
        assert_eq!(res.status(), 200);
        Self {
            body: Box::pin(res.bytes_stream().map(|r| r.map(|b| b.to_vec()))),
            buf: String::new(),
        }
    }

    /// The next event (keep-alives skipped), or `None` when nothing arrives in time.
    async fn next(&mut self, within: Duration) -> Option<Sse> {
        let deadline = Instant::now() + within;
        loop {
            if let Some(end) = self.buf.find("\n\n") {
                let block: String = self.buf.drain(..end + 2).collect();
                let mut ev = Sse {
                    event: "message".into(),
                    data: Value::Null,
                };
                let mut data = String::new();
                for line in block.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        ev.event = v.trim().to_owned();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v.trim_start());
                    }
                }
                if data.is_empty() {
                    continue;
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
}

async fn open_stream(server: &TestServer, web: &WebClient, topics: &str) -> reqwest::Response {
    web.http_client()
        .get(server.url(&format!("/api/v1/events?topics={}", urlencode(topics))))
        .header("accept", "text/event-stream")
        .send()
        .await
        .unwrap()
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
