//! HAL-1612: runners on the server. A one-time registration token becomes a runner's own
//! credential; a runner leases only jobs from repositories it serves; heartbeats keep a lease
//! and say when to stop; logs and results land on the job; a job's token fetches its
//! repository's code while the job runs and does nothing else; removing a runner puts its job
//! back in the queue.

use std::time::Duration;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

struct Account {
    web: WebClient,
    work: Git,
}

async fn account(server: &TestServer, name: &str) -> Account {
    let web = server.sign_up(name).await;
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = web
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join(format!("{name}-app")));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + &format!("/{name}/app.git");
    work.run(&["remote", "add", "origin", &url]);
    Account { web, work }
}

impl Account {
    fn push(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let p = self.work.dir().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        self.work.run(&["add", "-A"]);
        self.work.run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@lorx.test",
            "commit",
            "-qm",
            "c",
        ]);
        self.work.run(&["push", "-q", "origin", "HEAD:main"]);
    }

    async fn registration_token(&self, path: &str) -> String {
        let res = self.web.post(path, json!({})).await;
        assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
        let body: Value = res.json().await.unwrap();
        assert!(
            body["command"]
                .as_str()
                .unwrap()
                .contains("bit runner register")
        );
        body["token"].as_str().unwrap().to_owned()
    }
}

/// A runner's side of the API: plain HTTP with its credential, no cookies.
struct RunnerClient {
    http: reqwest::Client,
    base: String,
    credential: String,
}

impl RunnerClient {
    async fn register(server: &TestServer, token: &str, name: &str) -> (StatusCode, Value) {
        let res = reqwest::Client::new()
            .post(format!("{}/api/v1/runner/register", server.base_url()))
            .json(&json!({ "token": token, "name": name, "labels": ["fast"], "os": "linux", "arch": "x64", "version": "t" }))
            .send()
            .await
            .unwrap();
        let s = res.status();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    async fn new(server: &TestServer, token: &str, name: &str) -> RunnerClient {
        let (s, body) = Self::register(server, token, name).await;
        assert_eq!(s, StatusCode::CREATED, "{body}");
        RunnerClient {
            http: reqwest::Client::new(),
            base: server.base_url(),
            credential: body["credential"].as_str().unwrap().to_owned(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let res = self
            .http
            .post(format!("{}/api/v1{path}", self.base))
            .bearer_auth(&self.credential)
            .json(&body)
            .send()
            .await
            .unwrap();
        let s = res.status();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    /// Leases a job, waiting a little for the push's run to be planned.
    async fn lease(&self, wait: u64) -> Option<Value> {
        let (s, body) = self
            .post("/runner/lease", json!({ "labels": [], "os": "linux", "arch": "x64", "version": "t", "wait_secs": wait }))
            .await;
        match s {
            StatusCode::OK => Some(body),
            StatusCode::NO_CONTENT => None,
            other => panic!("lease answered {other}: {body}"),
        }
    }
}

const CI: &str = "hello: echo hi\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_token_registers_one_runner_once() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let token = anna
        .registration_token("/api/v1/user/runners/registration-token")
        .await;
    assert!(token.starts_with("lorx_rr_"));
    let (s, body) = RunnerClient::register(&server, &token, "laptop").await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert!(body["credential"].as_str().unwrap().starts_with("lorx_rc_"));
    // os and arch are labels too.
    assert_eq!(body["runner"]["labels"], json!(["fast", "linux", "x64"]));
    // Once only.
    let (s, body) = RunnerClient::register(&server, &token, "again").await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("invalid_registration_token"))
    );
    // Something that isn't a registration token at all.
    let (s, _) = RunnerClient::register(&server, "lorx_pat_nope", "x").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["name"], "laptop");
    assert_eq!(list["items"][0]["state"], "idle");
    assert_eq!(list["items"][0]["scope"], "account");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_takes_only_jobs_from_the_repositories_it_serves() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let bob = account(&server, "bob").await;
    let bobs = RunnerClient::new(
        &server,
        &bob.registration_token("/api/v1/user/runners/registration-token")
            .await,
        "bobs",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    // anna's job is queued, and bob's runner never sees it.
    assert!(
        bobs.lease(2).await.is_none(),
        "bob's runner leased anna's job"
    );
    // A runner for anna's repository alone takes it.
    let annas = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/repos/anna/app/runners/registration-token")
            .await,
        "app-only",
    )
    .await;
    let job = annas
        .lease(10)
        .await
        .expect("anna's repo runner gets her job");
    assert_eq!(job["run"]["repo"], "anna/app");
    assert_eq!(job["key"], "hello");
    assert_eq!(job["spec"]["steps"][0]["run"], "echo hi");
    assert!(
        job["clone"]["token"]
            .as_str()
            .unwrap()
            .starts_with("lorx_jt_")
    );
    let list: Value = anna
        .web
        .get("/api/v1/repos/anna/app/runners")
        .await
        .json()
        .await
        .unwrap();
    let app_only = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "app-only")
        .unwrap();
    assert_eq!(app_only["state"], "busy");
    assert_eq!(app_only["scope"], "repo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_leased_job_logs_heartbeats_and_finishes() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "r",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = runner.lease(10).await.expect("a job");
    let id = job["id"].as_str().unwrap();

    let (s, beat) = runner
        .post(&format!("/runner/jobs/{id}/heartbeat"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(beat["continue"], true);
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/logs"),
            json!({ "lines": ["▶ hello", "hi"] }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = runner
        .post(&format!("/runner/jobs/{id}/finish"), json!({ "outcome": "passed", "result": { "steps": [{ "name": "hello", "outcome": "passed", "seconds": 0.1 }] } }))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    // Finishing twice: not ours any more.
    let (s, body) = runner
        .post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": "passed", "result": {} }),
        )
        .await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("job_not_held"))
    );

    // The run passed, and its log reads back.
    for _ in 0..50 {
        let run: Value = anna
            .web
            .get("/api/v1/repos/anna/app/runs/1")
            .await
            .json()
            .await
            .unwrap();
        if run["status"] == "passed" {
            let log: Value = anna
                .web
                .get(&format!("/api/v1/repos/anna/app/runs/1/jobs/{id}/log"))
                .await
                .json()
                .await
                .unwrap();
            let text = log.to_string();
            assert!(text.contains("hi"), "{text}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the run never passed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_token_fetches_its_repository_while_the_job_runs_and_nothing_more() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "r",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = runner.lease(10).await.expect("a job");
    let id = job["id"].as_str().unwrap();
    let token = job["clone"]["token"].as_str().unwrap();
    let url = job["clone"]["url"].as_str().unwrap();
    let commit = job["run"]["commit"].as_str().unwrap();

    let git_with = |dir: &str, args: &[&str]| {
        let d = server.scratch().join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::process::Command::new("git")
            .arg("-C")
            .arg(&d)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!("Authorization: Bearer {token}"),
            )
            .output()
            .unwrap()
    };
    assert!(git_with("fetch1", &["init", "-q"]).status.success());
    let fetched = git_with("fetch1", &["fetch", "-q", "--depth=1", url, commit]);
    assert!(
        fetched.status.success(),
        "{}",
        String::from_utf8_lossy(&fetched.stderr)
    );
    // Never a push.
    assert!(
        git_with("fetch1", &["checkout", "-q", "FETCH_HEAD"])
            .status
            .success()
    );
    let pushed = git_with("fetch1", &["push", "-q", url, "HEAD:refs/heads/sneaky"]);
    assert!(!pushed.status.success(), "a job token pushed");
    // Nor the API: it isn't anyone.
    let me = reqwest::Client::new()
        .get(format!("{}/api/v1/me", server.base_url()))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);

    // Once the job is done, the token is dead.
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": "passed", "result": {} }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(git_with("fetch2", &["init", "-q"]).status.success());
    let after = git_with("fetch2", &["fetch", "-q", "--depth=1", url, commit]);
    assert!(
        !after.status.success(),
        "a finished job's token still fetched"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_runner_puts_its_job_back_and_its_credential_stops_working() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let first = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "first",
    )
    .await;
    let second = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "second",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = first.lease(10).await.expect("a job");
    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let first_id = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "first")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = anna
        .web
        .send(
            Method::DELETE,
            &format!("/api/v1/user/runners/{first_id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    // Its credential is gone.
    let (s, body) = first
        .post(
            "/runner/lease",
            json!({ "os": "linux", "arch": "x64", "version": "t" }),
        )
        .await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("invalid_runner_credential"))
    );
    // And its job goes to the other runner.
    let again = second.lease(10).await.expect("the job, requeued");
    assert_eq!(again["id"], job["id"]);
    assert_eq!(again["attempt"], 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_job_tells_its_runner_to_stop() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "r",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", "slow: sleep 60\n")]);
    let job = runner.lease(10).await.expect("a job");
    let id = job["id"].as_str().unwrap();
    let res = anna
        .web
        .post("/api/v1/repos/anna/app/runs/1/cancel", json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    let (_, beat) = runner
        .post(&format!("/runner/jobs/{id}/heartbeat"), json!({}))
        .await;
    assert_eq!(beat["continue"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draining_runner_takes_nothing_new() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "r",
    )
    .await;
    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let res = anna
        .web
        .post(
            &format!("/api/v1/user/runners/{id}/drain"),
            json!({ "draining": true }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    assert!(runner.lease(2).await.is_none());
    let res = anna
        .web
        .post(
            &format!("/api/v1/user/runners/{id}/drain"),
            json!({ "draining": false }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(runner.lease(10).await.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_jobs_log_stops_at_its_cap_and_says_so() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "r",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = runner.lease(10).await.expect("a job");
    let id = job["id"].as_str().unwrap();
    let store = &server.state.store;
    let lines = |n: usize, tag: &str| (0..n).map(|i| format!("{tag}{i}")).collect::<Vec<_>>();
    assert_eq!(
        store
            .append_runner_log(id, &lines(3, "a"), 5, 1_000_000)
            .await
            .unwrap(),
        3
    );
    // Two lines of room: one line kept, and the note that the log stops.
    assert_eq!(
        store
            .append_runner_log(id, &lines(4, "b"), 5, 1_000_000)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        store
            .append_runner_log(id, &lines(4, "c"), 5, 1_000_000)
            .await
            .unwrap(),
        0
    );
    let kept: Vec<String> = store
        .log_lines(id, 0, 100)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    assert_eq!(kept.len(), 5);
    assert_eq!(kept[..4], ["a0", "a1", "a2", "b0"]);
    assert!(kept[4].contains("at most 5 lines"), "{kept:?}");
    // Over HTTP, too many lines in one call is refused outright.
    let many: Vec<String> = lines(2_001, "x");
    let (s, _) = runner
        .post(&format!("/runner/jobs/{id}/logs"), json!({ "lines": many }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_log_cap_counts_bytes_keeps_a_batch_that_fits_and_resets_each_attempt() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let first = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "first",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = first.lease(10).await.expect("a job");
    let id = job["id"].as_str().unwrap().to_owned();
    let store = &server.state.store;
    let log = || async {
        store
            .log_lines(&id, 0, 100)
            .await
            .unwrap()
            .into_iter()
            .map(|(_, l, _)| l)
            .collect::<Vec<String>>()
    };
    // A batch that exactly fills the room left (4 of 5, with a line kept for the closing note)
    // is kept whole.
    let four: Vec<String> = (0..4).map(|i| format!("l{i}")).collect();
    assert_eq!(
        store
            .append_runner_log(&id, &four, 5, 1_000_000)
            .await
            .unwrap(),
        4
    );
    assert_eq!(
        store
            .append_runner_log(&id, &["more".into()], 5, 1_000_000)
            .await
            .unwrap(),
        1
    );
    let kept = log().await;
    assert_eq!(kept[..4], ["l0", "l1", "l2", "l3"]);
    assert!(kept[4].starts_with("… the log stops here"), "{kept:?}");

    // The next attempt starts with the whole allowance, after the line the requeue wrote.
    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let first_id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let res = anna
        .web
        .send(
            Method::DELETE,
            &format!("/api/v1/user/runners/{first_id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let second = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "second",
    )
    .await;
    let again = second.lease(10).await.expect("the job, requeued");
    assert_eq!(again["attempt"], 2);
    // Bytes count too: 10 bytes of room keeps one 6-byte line, then stops.
    let big: Vec<String> = vec!["abcdef".into(), "ghijkl".into()];
    assert_eq!(
        store.append_runner_log(&id, &big, 100, 10).await.unwrap(),
        2
    );
    let kept = log().await;
    let from = kept
        .iter()
        .position(|l| l.contains("during attempt 1"))
        .expect("the requeue's line");
    assert_eq!(kept[from + 1], "abcdef");
    assert!(
        kept[from + 2].starts_with("… the log stops here"),
        "{kept:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_a_browser_session_manages_runners_not_a_token() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let res = anna
        .web
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "ci", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write", "runs": "write" } }),
        )
        .await;
    let token = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let http = reqwest::Client::new();
    for (method, path) in [
        (Method::GET, "/api/v1/user/runners"),
        (Method::GET, "/api/v1/repos/anna/app/runners"),
        (Method::POST, "/api/v1/user/runners/registration-token"),
        (
            Method::POST,
            "/api/v1/repos/anna/app/runners/registration-token",
        ),
        (Method::DELETE, "/api/v1/user/runners/nope"),
        (Method::POST, "/api/v1/user/runners/nope/drain"),
    ] {
        let res = http
            .request(method.clone(), format!("{}{path}", server.base_url()))
            .bearer_auth(&token)
            .json(&json!({ "draining": true }))
            .send()
            .await
            .unwrap();
        let s = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        assert_eq!(
            (s, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("session_required")),
            "{method} {path}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_removed_while_it_waits_for_work_gets_none() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "doomed",
    )
    .await;
    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    // It starts waiting with nothing queued...
    let waiting = tokio::spawn(async move {
        runner
            .post(
                "/runner/lease",
                json!({ "os": "linux", "arch": "x64", "version": "t", "wait_secs": 10 }),
            )
            .await
    });
    tokio::time::sleep(Duration::from_millis(700)).await;
    // ...is removed, and then work arrives.
    let res = anna
        .web
        .send(Method::DELETE, &format!("/api/v1/user/runners/{id}"), None)
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let (s, body) = waiting.await.unwrap();
    assert_ne!(s, StatusCode::OK, "a removed runner leased {body}");
    // The job is still there for a runner that exists.
    let other = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "other",
    )
    .await;
    let job = other.lease(10).await.expect("the job");
    assert_eq!(job["attempt"], 1);
}

// ---- HAL-2179: a waiting lease wakes on a job it could take, not on a 500 ms poll --------------

/// A server whose waiting leases look again only every 60 s on their own, so that within a test
/// only an event can explain a prompt lease.
async fn slow_backstop() -> TestServer {
    TestServer::builder()
        .configure(|c| c.actions.lease_backstop_secs = 60)
        .start()
        .await
}

/// Queues one job in `owner`/app straight in the store, as a planned run does, asking for
/// `labels`. The store writes its `job_queued` event in the same transaction.
async fn queue_job(server: &TestServer, owner: &str, labels: &[&str]) {
    let store = &server.state.store;
    let repo = store.repo_by_slug(owner, "app").await.unwrap().unwrap();
    store
        .create_run(lorx_db::NewRun {
            repo_id: repo.id,
            workflow: ".lorx/ci.yml".into(),
            trigger: "manual".into(),
            trigger_detail: "{}".into(),
            actor_id: None,
            commit_sha: "0".repeat(40),
            branch: Some("main".into()),
            problems: "[]".into(),
            keep_going: false,
            jobs: vec![lorx_db::NewRunJob {
                key: "hello".into(),
                job: "hello".into(),
                level: 0,
                needs: Vec::new(),
                spec: "{}".into(),
                labels: labels.iter().map(|l| l.to_string()).collect(),
            }],
        })
        .await
        .unwrap();
}

fn lease_queries(server: &TestServer) -> u64 {
    server
        .state
        .lease_queries
        .load(std::sync::atomic::Ordering::Relaxed)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_runner_gets_a_job_queued_later_at_once() {
    require_git();
    let server = slow_backstop().await;
    let anna = account(&server, "anna").await;
    let runner = std::sync::Arc::new(
        RunnerClient::new(
            &server,
            &anna
                .registration_token("/api/v1/user/runners/registration-token")
                .await,
            "quick",
        )
        .await,
    );
    let mut took = Vec::new();
    for _ in 0..20 {
        let waiting = {
            let runner = runner.clone();
            tokio::spawn(async move { runner.lease(20).await })
        };
        // Well into its wait: its first look found nothing.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let queued = std::time::Instant::now();
        queue_job(&server, "anna", &[]).await;
        let job = waiting
            .await
            .unwrap()
            .expect("the job queued while it waited");
        took.push(queued.elapsed());
        let id = job["id"].as_str().unwrap();
        let (s, body) = runner
            .post(
                &format!("/runner/jobs/{id}/finish"),
                json!({ "outcome": "passed", "result": { "steps": [] } }),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    }
    took.sort();
    // The 19th of 20: the 95th percentile.
    let p95 = took[18];
    eprintln!(
        "queued to leased over 20 trials: p95 {p95:?}, max {:?}",
        took[19]
    );
    assert!(
        p95 < Duration::from_millis(250),
        "queued to leased, p95 {p95:?} (all: {took:?})"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_idle_waiting_runner_asks_for_a_job_once() {
    require_git();
    let server = slow_backstop().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "idle",
    )
    .await;
    let before = lease_queries(&server);
    assert!(runner.lease(5).await.is_none());
    assert_eq!(lease_queries(&server) - before, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jobs_a_runner_cannot_take_do_not_wake_it() {
    require_git();
    let server = slow_backstop().await;
    let anna = account(&server, "anna").await;
    let _bob = account(&server, "bob").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "plain",
    )
    .await;
    let runner = std::sync::Arc::new(runner);
    let before = lease_queries(&server);
    let waiting = {
        let runner = runner.clone();
        tokio::spawn(async move { runner.lease(4).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    // A label it lacks, and another account's repository.
    queue_job(&server, "anna", &["gpu"]).await;
    queue_job(&server, "bob", &[]).await;
    assert!(waiting.await.unwrap().is_none());
    assert_eq!(lease_queries(&server) - before, 1);
    // The control: events do reach a waiting runner, and one it could take wakes it.
    let before = lease_queries(&server);
    let waiting = {
        let runner = runner.clone();
        tokio::spawn(async move { runner.lease(4).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    queue_job(&server, "anna", &[]).await;
    assert!(waiting.await.unwrap().is_some());
    assert_eq!(lease_queries(&server) - before, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_drained_while_it_waits_is_answered_at_once() {
    require_git();
    let server = slow_backstop().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "drained",
    )
    .await;
    let list: Value = anna
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let waiting = tokio::spawn(async move { runner.lease(20).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let drained = std::time::Instant::now();
    let res = anna
        .web
        .post(
            &format!("/api/v1/user/runners/{id}/drain"),
            json!({ "draining": true }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(waiting.await.unwrap().is_none());
    // Told by the drain itself, not the 60 s backstop or the 20 s wait.
    assert!(
        drained.elapsed() < Duration::from_secs(2),
        "{:?}",
        drained.elapsed()
    );
}

// ---- HAL-2180: a lease runs out on a timer, not at the next 10 s scan ---------------------------

/// A server whose leases last 2 s, and whose reaper sweeps on its own only every 60 s: within a
/// test, a prompt requeue can only be its timer.
async fn short_leases() -> TestServer {
    TestServer::builder()
        .configure(|c| {
            c.actions.lease_secs = 2;
            c.actions.reap_backstop_secs = 60;
        })
        .start()
        .await
}

fn reaper_sweeps(server: &TestServer) -> u64 {
    server
        .state
        .reaper_sweeps
        .load(std::sync::atomic::Ordering::Relaxed)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_whose_runner_stops_answering_is_requeued_when_its_lease_ends() {
    require_git();
    let server = short_leases().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "silent",
    )
    .await;
    let mut events = server.state.live.subscribe();
    queue_job(&server, "anna", &[]).await;
    let job = runner.lease(5).await.expect("the queued job");
    assert_eq!(job["heartbeat_every_secs"], 1);
    let id = job["id"].as_str().unwrap().to_owned();
    let lease_until: chrono::DateTime<chrono::Utc> =
        job["lease_until"].as_str().unwrap().parse().unwrap();
    // The runner never heartbeats. Watch for the job going back in the queue.
    let requeued_at = loop {
        let j = server.state.store.run_job(&id).await.unwrap().unwrap();
        if j.status == lorx_db::JobStatus::Queued {
            break chrono::Utc::now();
        }
        assert!(
            chrono::Utc::now() < lease_until + chrono::Duration::seconds(10),
            "still {:?} 10 s after its lease ended",
            j.status
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let late = requeued_at - lease_until;
    eprintln!(
        "requeued {} ms after its lease ended",
        late.num_milliseconds()
    );
    assert!(
        late < chrono::Duration::milliseconds(500),
        "requeued {late} after its lease ended"
    );
    // The event says it will be the next attempt.
    let attempt = loop {
        let live = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .expect("a job_queued for the requeue")
            .unwrap();
        if let lorx_core::Event::JobQueued { job, attempt, .. } = &live.event
            && *job == id
            && *attempt > 1
        {
            break *attempt;
        }
    };
    assert_eq!(attempt, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_nothing_running_the_reaper_does_not_sweep() {
    require_git();
    let server = short_leases().await;
    let _anna = account(&server, "anna").await;
    let before = reaper_sweeps(&server);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(reaper_sweeps(&server) - before, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_heartbeat_keeps_the_job_and_costs_the_reaper_no_sweep() {
    require_git();
    let server = short_leases().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "alive",
    )
    .await;
    queue_job(&server, "anna", &[]).await;
    let job = runner.lease(5).await.expect("the queued job");
    let id = job["id"].as_str().unwrap().to_owned();
    let before = reaper_sweeps(&server);
    // Four leases' worth of time, heartbeating as told: the timer fires at each old lease end,
    // finds the lease moved on, and sleeps again without sweeping.
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (s, body) = runner
            .post(&format!("/runner/jobs/{id}/heartbeat"), json!({}))
            .await;
        assert_eq!(s, StatusCode::OK, "{body}");
        assert_eq!(body["continue"], true, "{body}");
    }
    let j = server.state.store.run_job(&id).await.unwrap().unwrap();
    assert_eq!(j.status, lorx_db::JobStatus::Running);
    assert_eq!(j.attempt, 1);
    assert_eq!(reaper_sweeps(&server) - before, 0);
}

// ---- HAL-2181: a runner's stream tells it at once to stop a job it holds ----------------------

impl RunnerClient {
    /// Opens `GET /runner/stream`, and reads it until `ready`.
    async fn stream(&self) -> reqwest::Response {
        let mut res = self
            .http
            .get(format!("{}/api/v1/runner/stream", self.base))
            .bearer_auth(&self.credential)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let mut seen = String::new();
        while !seen.contains("event: ready") {
            let chunk = tokio::time::timeout(Duration::from_secs(5), res.chunk())
                .await
                .expect("ready")
                .unwrap()
                .expect("the stream stays open");
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        res
    }
}

/// The next `cancel` on a runner's stream, as JSON.
async fn next_cancel(res: &mut reqwest::Response, within: Duration) -> Value {
    let mut seen = String::new();
    let until = tokio::time::Instant::now() + within;
    loop {
        if let Some(at) = seen.find("event: cancel\n") {
            let rest = &seen[at..];
            if let Some(end) = rest.find("\n\n") {
                let data = rest[..end]
                    .lines()
                    .find_map(|l| l.strip_prefix("data: "))
                    .expect("a cancel carries data");
                return serde_json::from_str(data).unwrap();
            }
        }
        let chunk = tokio::time::timeout_at(until, res.chunk())
            .await
            .expect("a cancel on the stream")
            .unwrap()
            .expect("the stream stays open");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
}

async fn job_id_and_run(server: &TestServer, runner: &RunnerClient) -> (String, i64) {
    queue_job(server, "anna", &[]).await;
    let job = runner.lease(5).await.expect("the queued job");
    (
        job["id"].as_str().unwrap().to_owned(),
        job["run"]["number"].as_i64().unwrap(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_is_told_at_once_when_its_job_is_cancelled() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "listening",
    )
    .await;
    let mut stream = runner.stream().await;
    let (id, number) = job_id_and_run(&server, &runner).await;
    let asked = std::time::Instant::now();
    let res = anna
        .web
        .post(
            &format!("/api/v1/repos/anna/app/runs/{number}/cancel"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    let cancel = next_cancel(&mut stream, Duration::from_secs(2)).await;
    eprintln!(
        "cancel asked to cancel on the stream: {:?}",
        asked.elapsed()
    );
    assert_eq!(cancel, json!({ "job": id, "reason": "cancelled" }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_is_told_when_its_job_is_given_away() {
    require_git();
    let server = short_leases().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "late",
    )
    .await;
    let mut stream = runner.stream().await;
    // It leases, then never heartbeats: after the 2 s lease, the job is queued for another.
    let (id, _) = job_id_and_run(&server, &runner).await;
    let cancel = next_cancel(&mut stream, Duration::from_secs(6)).await;
    assert_eq!(cancel, json!({ "job": id, "reason": "given_away" }));
}

/// A job it finished itself is said to be `finished` (a runner has let it go by then and takes
/// no notice); another runner's job, whatever happens to it, is never mentioned.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn its_own_finished_job_is_finished_and_another_runner_s_is_never_mentioned() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let quiet = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "quiet",
    )
    .await;
    let busy = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "busy",
    )
    .await;
    let mut stream = quiet.stream().await;
    // Its own job, finished by itself: no cancel.
    let (mine, _) = job_id_and_run(&server, &quiet).await;
    let (s, _) = quiet
        .post(
            &format!("/runner/jobs/{mine}/finish"),
            json!({ "outcome": "passed", "result": { "steps": [] } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let finished = next_cancel(&mut stream, Duration::from_secs(2)).await;
    assert_eq!(finished, json!({ "job": mine, "reason": "finished" }));
    // Another runner's job, cancelled: not its business.
    let (_, number) = job_id_and_run(&server, &busy).await;
    let res = anna
        .web
        .post(
            &format!("/api/v1/repos/anna/app/runs/{number}/cancel"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    let silent = tokio::time::timeout(Duration::from_secs(2), async {
        next_cancel(&mut stream, Duration::from_secs(3)).await
    })
    .await;
    assert!(silent.is_err(), "a cancel it should not get: {silent:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_stream_is_not_found_where_it_is_switched_off() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.actions.runner_stream = false)
        .start()
        .await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "old",
    )
    .await;
    let res = runner
        .http
        .get(format!("{}/api/v1/runner/stream", runner.base))
        .bearer_auth(&runner.credential)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
