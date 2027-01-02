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
            .post("/runner/lease", json!({ "labels": [], "os": "linux", "arch": "x64", "version": "t", "wait_secs": wait, "secrets": true }))
            .await;
        match s {
            StatusCode::OK => Some(body),
            StatusCode::NO_CONTENT => None,
            other => panic!("lease answered {other}: {body}"),
        }
    }
}

const CI: &str = "hello: echo hi\n";

/// Reproduction for #153: an idle lease wait races the request timeout and can 504.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_idle_lease_ends_before_the_request_timeout() {
    require_git();
    let server = TestServer::builder()
        .request_timeout_ms(2_000)
        .start()
        .await;
    let anna = account(&server, "anna").await;
    let token = anna
        .registration_token("/api/v1/user/runners/registration-token")
        .await;
    let (s, body) = RunnerClient::register(&server, &token, "idle").await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let credential = body["credential"].as_str().unwrap();
    let started = std::time::Instant::now();
    let res = reqwest::Client::new()
        .post(server.url("/api/v1/runner/lease"))
        .bearer_auth(credential)
        .json(&json!({
            "labels": [],
            "os": "linux",
            "arch": "x64",
            "version": "t",
            "wait_secs": 30
        }))
        .send()
        .await
        .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(
        res.status(),
        StatusCode::NO_CONTENT,
        "idle lease answered {} after {elapsed:?}",
        res.status()
    );
    assert!(
        elapsed < Duration::from_millis(1_800),
        "lease waited {elapsed:?}, not well before the 2s request limit"
    );
}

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

// ---- HAL-2182: a job's log as it is written, over Server-Sent Events --------------------------

/// Reads SSE events from `res` until `want` of the named kind have arrived (or `within` passes),
/// returning each event as (name, id, data).
async fn read_events(
    res: &mut reqwest::Response,
    want: usize,
    kind: &str,
    within: Duration,
) -> Vec<(String, Option<String>, Value)> {
    let until = tokio::time::Instant::now() + within;
    let mut buf = String::new();
    let mut out = Vec::new();
    loop {
        while let Some(end) = buf.find("\n\n") {
            let block: String = buf.drain(..end + 2).collect();
            let mut name = String::from("message");
            let mut id = None;
            let mut data = String::new();
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("event: ") {
                    name = v.to_owned();
                } else if let Some(v) = line.strip_prefix("id: ") {
                    id = Some(v.to_owned());
                } else if let Some(v) = line.strip_prefix("data: ") {
                    data.push_str(v);
                }
            }
            if !data.is_empty() {
                out.push((name, id, serde_json::from_str(&data).unwrap_or(Value::Null)));
            }
        }
        if out.iter().filter(|(n, _, _)| n == kind).count() >= want {
            return out;
        }
        match tokio::time::timeout_at(until, res.chunk()).await {
            Ok(Ok(Some(c))) => buf.push_str(&String::from_utf8_lossy(&c)),
            _ => return out,
        }
    }
}

async fn log_stream(
    anna: &Account,
    number: i64,
    job: &str,
    last_id: Option<i64>,
) -> reqwest::Response {
    let mut req = anna.web.http_client().get(anna.web.url(&format!(
        "/api/v1/repos/anna/app/runs/{number}/jobs/{job}/log/stream"
    )));
    if let Some(id) = last_id {
        req = req.header("last-event-id", id.to_string());
    }
    let res = req.send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    res
}

async fn send_lines(runner: &RunnerClient, job: &str, lines: &[&str]) {
    let (s, body) = runner
        .post(
            &format!("/runner/jobs/{job}/logs"),
            json!({ "lines": lines }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
}

fn lines_of(events: &[(String, Option<String>, Value)]) -> Vec<(i64, String)> {
    events
        .iter()
        .filter(|(n, _, _)| n == "lines")
        .flat_map(|(_, _, d)| d["lines"].as_array().cloned().unwrap_or_default())
        .map(|l| {
            (
                l["seq"].as_i64().unwrap(),
                l["line"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_the_runner_sends_reaches_an_open_log_at_once() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "talker",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    let mut stream = log_stream(&anna, number, &job, None).await;
    // Well into its wait, with nothing written yet.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut took = Vec::new();
    for i in 0..5 {
        let sent = std::time::Instant::now();
        send_lines(&runner, &job, &[&format!("line {i}")]).await;
        let events = read_events(&mut stream, 1, "lines", Duration::from_secs(5)).await;
        took.push(sent.elapsed());
        assert_eq!(lines_of(&events), [(i + 1, format!("line {i}"))]);
    }
    eprintln!("line sent to line on the stream: {took:?}");
    assert!(took.iter().all(|t| *t < Duration::from_secs(1)), "{took:?}");
    // The job finishing ends the stream with `finished`.
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{job}/finish"),
            json!({ "outcome": "passed", "result": { "steps": [] } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let events = read_events(&mut stream, 1, "finished", Duration::from_secs(5)).await;
    assert!(events.iter().any(|(n, _, _)| n == "finished"), "{events:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_log_stream_reconnecting_gets_each_missed_line_once_in_order() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "chatty",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    send_lines(&runner, &job, &["one", "two", "three"]).await;
    let mut first = log_stream(&anna, number, &job, None).await;
    let events = read_events(&mut first, 1, "lines", Duration::from_secs(5)).await;
    assert_eq!(
        lines_of(&events),
        [(1, "one".into()), (2, "two".into()), (3, "three".into())]
    );
    // The event's id is the last line's seq: what the browser sends back on reconnecting.
    assert_eq!(events[0].1.as_deref(), Some("3"));
    drop(first);
    // Lines written while it was away, across more than one page.
    let many: Vec<String> = (4..=1205).map(|i| format!("l{i}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    send_lines(&runner, &job, &refs).await;
    let mut again = log_stream(&anna, number, &job, Some(3)).await;
    let events = read_events(&mut again, 2, "lines", Duration::from_secs(5)).await;
    let got = lines_of(&events);
    assert_eq!(got.len(), 1202, "every missed line, once");
    assert!(got.windows(2).all(|w| w[1].0 == w[0].0 + 1), "in order");
    assert_eq!(got[0], (4, "l4".into()));
    assert_eq!(got.last().cloned(), Some((1205, "l1205".into())));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_status_change_reaches_the_run_page_s_stream_at_once() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "mover",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    let mut events = anna
        .web
        .http_client()
        .get(
            anna.web
                .url(&format!("/api/v1/events?topics=run:anna/app%23{number}")),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(events.status(), StatusCode::OK);
    let ready = read_events(&mut events, 1, "ready", Duration::from_secs(5)).await;
    assert!(ready.iter().any(|(n, _, _)| n == "ready"));
    let finished = std::time::Instant::now();
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{job}/finish"),
            json!({ "outcome": "passed", "result": { "steps": [] } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let got = read_events(&mut events, 1, "job_finished", Duration::from_secs(5)).await;
    let took = finished.elapsed();
    eprintln!("job finished to job_finished on the run's stream: {took:?}");
    assert!(got.iter().any(|(n, _, _)| n == "job_finished"), "{got:?}");
    assert!(took < Duration::from_secs(1), "{took:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lines_sent_just_before_the_finish_arrive_before_finished() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "last-words",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    let mut stream = log_stream(&anna, number, &job, None).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The last lines and the finish, back to back, as a runner sends them.
    send_lines(&runner, &job, &["■ build: failed", "(lorx-runner: exit 1)"]).await;
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{job}/finish"),
            json!({ "outcome": "failed", "result": { "steps": [] } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let events = read_events(&mut stream, 1, "finished", Duration::from_secs(5)).await;
    let finished_at = events
        .iter()
        .position(|(n, _, _)| n == "finished")
        .expect("finished");
    assert_eq!(
        lines_of(&events[..finished_at]),
        [
            (1, "■ build: failed".into()),
            (2, "(lorx-runner: exit 1)".into())
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_log_stream_ends_when_its_reader_signs_out() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.live.recheck_secs = 1)
        .start()
        .await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "private",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    let mut stream = log_stream(&anna, number, &job, None).await;
    let res = anna.web.post("/api/v1/auth/signout", json!({})).await;
    assert!(res.status().is_success(), "{}", res.status());
    // Lines keep coming; the signed-out reader's stream must end instead of carrying them.
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            send_lines(&runner, &job, &["still running"]).await;
            match tokio::time::timeout(Duration::from_millis(300), stream.chunk()).await {
                Ok(Ok(None)) | Ok(Err(_)) => return,
                _ => {}
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the stream outlived the session");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn log_streams_count_against_the_client_s_stream_limit() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.live.max_streams_per_client = 2)
        .start()
        .await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "popular",
    )
    .await;
    let (job, number) = job_id_and_run(&server, &runner).await;
    let _a = log_stream(&anna, number, &job, None).await;
    let _b = log_stream(&anna, number, &job, None).await;
    let third = anna
        .web
        .http_client()
        .get(anna.web.url(&format!(
            "/api/v1/repos/anna/app/runs/{number}/jobs/{job}/log/stream"
        )))
        .send()
        .await
        .unwrap();
    assert_eq!(third.status(), StatusCode::TOO_MANY_REQUESTS);
}

// ---- HAL-2343: a job is given the secrets it names, and they never reach a stored log --------

/// A server that keeps secrets, and its key file's directory (kept alive with it).
async fn keeps_secrets() -> (TestServer, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("secrets.key");
    std::fs::write(&key, hex::encode([11u8; 32])).unwrap();
    let server = TestServer::builder()
        .configure(move |c| c.secrets.master_key_file = Some(key))
        .start()
        .await;
    (server, dir)
}

async fn set_secret(a: &Account, path: &str, value: &str) {
    let res = a
        .web
        .send(Method::PUT, path, Some(json!({ "value": value })))
        .await;
    assert_eq!(
        res.status(),
        StatusCode::OK,
        "{}",
        res.text().await.unwrap()
    );
}

/// An account secret, given to these repositories (HAL-2364).
async fn set_account_secret(a: &Account, name: &str, value: &str, repos: &[&str]) {
    let res = a
        .web
        .send(
            Method::PUT,
            &format!("/api/v1/user/secrets/{name}"),
            Some(json!({ "value": value, "repositories": repos })),
        )
        .await;
    assert_eq!(
        res.status(),
        StatusCode::OK,
        "{}",
        res.text().await.unwrap()
    );
}

/// The runs of anna/app once there are `n` of them, newest first.
async fn runs_once(server: &TestServer, n: usize) -> Vec<lorx_db::Run> {
    let repo = server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    for _ in 0..100 {
        let runs = server
            .state
            .store
            .runs_of_repo(&repo.id, &Default::default(), 20)
            .await
            .unwrap();
        if runs.len() >= n {
            return runs;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never {n} runs");
}

/// The stored log of a run's only job.
async fn only_job_log(
    server: &TestServer,
    run: &lorx_db::Run,
) -> (lorx_db::JobStatus, Vec<String>) {
    let jobs = server.state.store.run_jobs(&run.id).await.unwrap();
    assert_eq!(jobs.len(), 1);
    let lines = server
        .state
        .store
        .log_lines(&jobs[0].id, 0, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    (jobs[0].status, lines)
}

/// HAL-2364: an account's secret reaches only the repositories listed for it, all the
/// account's own; a job elsewhere fails saying the secret isn't given to its repository.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_account_secret_reaches_only_the_repositories_it_is_given_to() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    let res = anna
        .web
        .post(
            "/api/v1/repos",
            json!({ "name": "site", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    // Given to site only. A new secret with no list reaches nothing, and says so.
    let res = anna
        .web
        .send(
            Method::PUT,
            "/api/v1/user/secrets/LONELY",
            Some(json!({ "value": "lonely-value" })),
        )
        .await;
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["secret"]["repositories"], json!([]));
    assert!(
        body["warning"].as_str().unwrap().contains("no repository"),
        "{body}"
    );
    set_account_secret(&anna, "NPM_TOKEN", "account-npm-value", &["anna/site"]).await;
    let list: Value = anna
        .web
        .get("/api/v1/user/secrets")
        .await
        .json()
        .await
        .unwrap();
    let npm = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "NPM_TOKEN")
        .unwrap();
    assert_eq!(npm["repositories"], json!(["anna/site"]));

    // Someone else's repository, or none at all, can't be given one.
    let bob = server.sign_up("bob").await;
    let res = bob
        .post(
            "/api/v1/repos",
            json!({ "name": "x", "visibility": "public" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    for slug in ["bob/x", "anna/nope", "nonsense"] {
        let res = anna
            .web
            .send(
                Method::PUT,
                "/api/v1/user/secrets/NPM_TOKEN/repositories",
                Some(json!({ "repositories": [slug] })),
            )
            .await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{slug}");
    }
    // A repository's own secret has no list.
    let res = anna
        .web
        .send(
            Method::PUT,
            "/api/v1/repos/anna/app/secrets/OWN",
            Some(json!({ "value": "own-value", "repositories": ["anna/app"] })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "reach",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "publish:\n  secrets: [NPM_TOKEN]\n  run: echo publishing\n",
    )]);
    let runs = runs_once(&server, 1).await;
    assert!(
        runner.lease(2).await.is_none(),
        "app was given site's secret"
    );
    let (status, lines) = only_job_log(&server, &runs[0]).await;
    assert_eq!(status, lorx_db::JobStatus::Failed);
    assert!(
        lines[0].contains("NPM_TOKEN are not given to this repository"),
        "{lines:?}"
    );

    // Given to app as well: its next run has it.
    let res = anna
        .web
        .send(
            Method::PUT,
            "/api/v1/user/secrets/NPM_TOKEN/repositories",
            Some(json!({ "repositories": ["anna/site", "anna/app"] })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["repositories"], json!(["anna/app", "anna/site"]));
    anna.push(&[("README.md", "again\n")]);
    let job = runner.lease(10).await.expect("the publish job");
    assert_eq!(job["secrets"], json!({ "NPM_TOKEN": "account-npm-value" }));
    // The secret stops reaching app mid-job, and the server forgets the job's masker (as after a
    // restart): what the job prints is still masked.
    let id = job["id"].as_str().unwrap().to_owned();
    let res = anna
        .web
        .send(
            Method::PUT,
            "/api/v1/user/secrets/NPM_TOKEN/repositories",
            Some(json!({ "repositories": ["anna/site"] })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    server.state.job_masks.forget(&id);
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/logs"),
            json!({ "lines": ["npm: account-npm-value"] }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let stored: Vec<String> = server
        .state
        .store
        .log_lines(&id, 0, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    assert_eq!(stored, ["npm: ***"]);

    // Replacing the value keeps the reach; deleting the secret takes it.
    set_secret(
        &anna,
        "/api/v1/user/secrets/NPM_TOKEN",
        "account-npm-value-2",
    )
    .await;
    let list: Value = anna
        .web
        .get("/api/v1/user/secrets")
        .await
        .json()
        .await
        .unwrap();
    let npm = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "NPM_TOKEN")
        .unwrap();
    assert_eq!(npm["repositories"], json!(["anna/site"]));
    let res = anna
        .web
        .send(Method::DELETE, "/api/v1/user/secrets/NPM_TOKEN", None)
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    set_secret(
        &anna,
        "/api/v1/user/secrets/NPM_TOKEN",
        "account-npm-value-3",
    )
    .await;
    let list: Value = anna
        .web
        .get("/api/v1/user/secrets")
        .await
        .json()
        .await
        .unwrap();
    let npm = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "NPM_TOKEN")
        .unwrap();
    assert_eq!(
        npm["repositories"],
        json!([]),
        "a new secret of the same name starts reaching nothing"
    );
    // The deleted secret's reach went with it: no row is left (LONELY reaches nothing, and the
    // new NPM_TOKEN nothing yet).
    assert_eq!(server.state.store.secret_reach_rows().await.unwrap(), 0);

    // A deleted repository can't be given one.
    let res = anna
        .web
        .post(
            "/api/v1/repos",
            json!({ "name": "old", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let old = server
        .state
        .store
        .repo_by_slug("anna", "old")
        .await
        .unwrap()
        .unwrap();
    assert!(
        server
            .state
            .store
            .soft_delete_repo(&old.id, chrono::Duration::days(30))
            .await
            .unwrap()
    );
    let res = anna
        .web
        .send(
            Method::PUT,
            "/api/v1/user/secrets/NPM_TOKEN/repositories",
            Some(json!({ "repositories": ["anna/old"] })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let anna_id = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap()
        .id;
    let audit = server
        .state
        .store
        .audit_for_user(&anna_id, None, 100)
        .await
        .unwrap();
    assert!(
        audit.iter().any(|e| e.action == "secret.reach"),
        "{audit:?}"
    );
}

/// HAL-2364: a run at a commit that is on no branch or tag (a run started by hand can name any
/// commit, an imported pull request's included) gives its jobs no secrets. Tagged, it does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_at_a_commit_on_no_branch_or_tag_gets_no_secrets() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "deploy-value",
    )
    .await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "strays",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [DEPLOY_TOKEN]\n  run: echo deploying\n",
    )]);
    let finish = |job: Value| {
        let runner = &runner;
        async move {
            let id = job["id"].as_str().unwrap().to_owned();
            let (s, _) = runner
                .post(
                    &format!("/runner/jobs/{id}/finish"),
                    json!({ "outcome": "passed", "result": { "steps": [] } }),
                )
                .await;
            assert_eq!(s, StatusCode::NO_CONTENT);
        }
    };
    let job = runner.lease(10).await.expect("main's deploy");
    assert_eq!(job["secrets"]["DEPLOY_TOKEN"], "deploy-value");
    finish(job).await;

    // A commit pushed on a branch, then the branch deleted: the commit is on nothing.
    anna.work.run(&["switch", "-qc", "side"]);
    std::fs::write(anna.work.dir().join("side.txt"), "side\n").unwrap();
    anna.work.run(&["add", "-A"]);
    anna.work.run(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@lorx.test",
        "commit",
        "-qm",
        "side",
    ]);
    let sha = anna.work.run(&["rev-parse", "HEAD"]).trim().to_owned();
    anna.work.run(&["push", "-q", "origin", "side"]);
    if let Some(job) = runner.lease(10).await {
        finish(job).await;
    }
    anna.work.run(&["push", "-q", "origin", ":side"]);

    let before = runs_once(&server, 1).await.len();
    let res = anna
        .web
        .post("/api/v1/repos/anna/app/runs", json!({ "ref": sha }))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let runs = runs_once(&server, before + 1).await;
    assert!(
        runner.lease(2).await.is_none(),
        "a stray commit's job was given secrets"
    );
    let (status, lines) = only_job_log(&server, &runs[0]).await;
    assert_eq!(status, lorx_db::JobStatus::Failed);
    assert!(lines[0].contains("not on any branch or tag"), "{lines:?}");
    let anna_id = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap()
        .id;
    let audit = server
        .state
        .store
        .audit_for_user(&anna_id, None, 100)
        .await
        .unwrap();
    assert!(
        audit.iter().any(|e| e.action == "secret.withheld"),
        "{audit:?}"
    );

    // Tagged, it is the core team's again.
    anna.work.run(&["tag", "v1", &sha]);
    anna.work.run(&["push", "-q", "origin", "v1"]);
    if let Some(job) = runner.lease(3).await {
        // A tag push may run the workflow itself.
        assert_eq!(job["secrets"]["DEPLOY_TOKEN"], "deploy-value");
        finish(job).await;
    }
    let res = anna
        .web
        .post("/api/v1/repos/anna/app/runs", json!({ "ref": sha }))
        .await;
    assert_eq!(res.status(), 201);
    let job = runner.lease(10).await.expect("the tagged commit's deploy");
    assert_eq!(job["secrets"]["DEPLOY_TOKEN"], "deploy-value");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_is_given_the_secrets_it_names_the_repository_s_first() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "repo-deploy-value",
    )
    .await;
    set_account_secret(&anna, "DEPLOY_TOKEN", "account-deploy-value", &["anna/app"]).await;
    set_account_secret(&anna, "NPM_TOKEN", "account-npm-value", &["anna/app"]).await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/UNNAMED",
        "never-given-value",
    )
    .await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "deployer",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [DEPLOY_TOKEN, NPM_TOKEN]\n  run: echo deploying\n",
    )]);
    let job = runner.lease(10).await.expect("the deploy job");
    assert_eq!(
        job["secrets"],
        json!({ "DEPLOY_TOKEN": "repo-deploy-value", "NPM_TOKEN": "account-npm-value" }),
        "only what it names, the repository's over the account's"
    );
    let id = job["id"].as_str().unwrap().to_owned();

    // The runner sends a line with a value in it, as is and base64'd: stored masked.
    let b64 = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        "repo-deploy-value",
    );
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/logs"),
            json!({ "lines": [format!("token is repo-deploy-value, or {b64}"), "npm: account-npm-value"] }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let stored: Vec<String> = server
        .state
        .store
        .log_lines(&id, 0, 100)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    assert_eq!(stored, ["token is ***, or ***", "npm: ***"]);

    // The result it finishes with is masked too.
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": "failed", "result": { "steps": [], "error": "deploy refused repo-deploy-value" } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let done = server.state.store.run_job(&id).await.unwrap().unwrap();
    assert!(
        !done.result.contains("repo-deploy-value"),
        "{}",
        done.result
    );
    assert!(
        done.result.contains("deploy refused ***"),
        "{}",
        done.result
    );

    // Every delivery is audited, by name.
    let audit = server
        .state
        .store
        .audit_for_user(
            &server
                .state
                .store
                .user_by_username("anna")
                .await
                .unwrap()
                .unwrap()
                .id,
            None,
            50,
        )
        .await
        .unwrap();
    let delivered: Vec<_> = audit
        .iter()
        .filter(|e| e.action == "secret.deliver")
        .collect();
    assert_eq!(delivered.len(), 1, "{audit:?}");
    let recorded = format!("{:?}", delivered[0]);
    assert!(
        recorded.contains("DEPLOY_TOKEN") && recorded.contains(&id),
        "{recorded}"
    );
    assert!(!recorded.contains("repo-deploy-value"), "{recorded}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_naming_a_secret_that_is_not_set_fails_without_being_run() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "careful",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [MISSING_TOKEN]\n  run: echo never\n",
    )]);
    // The run is planned; the lease finds its job, fails it, and has nothing to give.
    for _ in 0..50 {
        if server
            .state
            .store
            .runs_of_repo(
                &server
                    .state
                    .store
                    .repo_by_slug("anna", "app")
                    .await
                    .unwrap()
                    .unwrap()
                    .id,
                &Default::default(),
                5,
            )
            .await
            .unwrap()
            .len()
            == 1
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        runner.lease(2).await.is_none(),
        "a job without its secrets was handed out"
    );
    let repo = server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let run = &server
        .state
        .store
        .runs_of_repo(&repo.id, &Default::default(), 5)
        .await
        .unwrap()[0];
    let jobs = server.state.store.run_jobs(&run.id).await.unwrap();
    assert_eq!(jobs[0].status, lorx_db::JobStatus::Failed);
    assert!(
        jobs[0].result.contains("MISSING_TOKEN"),
        "{}",
        jobs[0].result
    );
    let lines: Vec<String> = server
        .state
        .store
        .log_lines(&jobs[0].id, 0, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    assert!(lines[0].contains("not set: MISSING_TOKEN"), "{lines:?}");
}

/// Prod (`bit 0.1.7`) leased a job that named `FAKE_TOKEN`, the audit log recorded
/// `secret.deliver`, and the step saw an empty variable. That runner never reads the lease's
/// `secrets` map. A runner that does not say it takes secrets must not be given the values,
/// and the job must fail rather than run with an empty environment.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_that_does_not_take_secrets_is_not_given_them() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    let value = "fake-token-len-20!!!";
    assert_eq!(value.len(), 20);
    set_secret(&anna, "/api/v1/repos/anna/app/secrets/FAKE_TOKEN", value).await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "old-bit",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [FAKE_TOKEN]\n  run: echo \"len=${#FAKE_TOKEN}\" && echo \"val=$FAKE_TOKEN\"\n",
    )]);
    let _ = runs_once(&server, 1).await;
    let (s, body) = runner
        .post(
            "/runner/lease",
            json!({
                "labels": [],
                "os": "linux",
                "arch": "x64",
                "version": "bit 0.1.7",
                "wait_secs": 10
            }),
        )
        .await;
    assert_ne!(
        s,
        StatusCode::OK,
        "an old runner was given the job (and its secrets): {body}"
    );
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    assert!(
        body.get("secrets").is_none() || body["secrets"].is_null(),
        "secret values reached a runner that cannot take them: {body}"
    );
    let runs = runs_once(&server, 1).await;
    let (status, lines) = only_job_log(&server, &runs[0]).await;
    assert_eq!(status, lorx_db::JobStatus::Failed, "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("cannot take secrets")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains(value)),
        "the value reached the log: {lines:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_naming_no_secrets_is_given_none() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
        "repo-deploy-value",
    )
    .await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "plain",
    )
    .await;
    anna.push(&[(".lorx/actions/ci.yml", CI)]);
    let job = runner.lease(10).await.expect("the job");
    assert_eq!(job["secrets"], json!({}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_secret_with_quotes_and_backslashes_is_masked_in_the_stored_result() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    let value = r#"p"ass\word-1"#;
    set_secret(&anna, "/api/v1/repos/anna/app/secrets/TRICKY", value).await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "escaper",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [TRICKY]\n  run: echo hi\n",
    )]);
    let job = runner.lease(10).await.expect("the job");
    let id = job["id"].as_str().unwrap().to_owned();
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": "failed", "result": { "steps": [], "error": format!("refused {value}") } }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let done = server.state.store.run_job(&id).await.unwrap().unwrap();
    // Neither as it is nor as JSON escapes it.
    let escaped = serde_json::to_string(value).unwrap();
    assert!(!done.result.contains(value), "{}", done.result);
    assert!(
        !done.result.contains(escaped.trim_matches('"')),
        "{}",
        done.result
    );
    assert!(done.result.contains("refused ***"), "{}", done.result);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_naming_secrets_on_a_server_without_a_key_fails_saying_so() {
    require_git();
    let server = TestServer::start().await;
    let anna = account(&server, "anna").await;
    let runner = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "keyless",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [ANY]\n  run: echo never\n",
    )]);
    let repo = server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    for _ in 0..50 {
        if !server
            .state
            .store
            .runs_of_repo(&repo.id, &Default::default(), 5)
            .await
            .unwrap()
            .is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(runner.lease(2).await.is_none());
    let run = &server
        .state
        .store
        .runs_of_repo(&repo.id, &Default::default(), 5)
        .await
        .unwrap()[0];
    let jobs = server.state.store.run_jobs(&run.id).await.unwrap();
    assert_eq!(jobs[0].status, lorx_db::JobStatus::Failed);
    assert!(jobs[0].result.contains("keeps none"), "{}", jobs[0].result);
}

/// A job's masker made again after a restart, with one of its secrets deleted meanwhile, still
/// masks the others; and a stray finish from a runner that does not hold the job lets go of
/// nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn masking_survives_a_restart_a_deleted_secret_and_a_stray_finish() {
    require_git();
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/KEPT_TOKEN",
        "kept-value-123",
    )
    .await;
    set_secret(
        &anna,
        "/api/v1/repos/anna/app/secrets/GONE_TOKEN",
        "gone-value-456",
    )
    .await;
    let token = anna
        .registration_token("/api/v1/user/runners/registration-token")
        .await;
    let runner = RunnerClient::new(&server, &token, "holder").await;
    let other = RunnerClient::new(
        &server,
        &anna
            .registration_token("/api/v1/user/runners/registration-token")
            .await,
        "stranger",
    )
    .await;
    anna.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [KEPT_TOKEN, GONE_TOKEN]\n  run: echo hi\n",
    )]);
    let job = runner.lease(10).await.expect("the job");
    let id = job["id"].as_str().unwrap().to_owned();
    // A stray finish from a runner that does not hold it: refused, and the masker stays.
    let (s, _) = other
        .post(
            &format!("/runner/jobs/{id}/finish"),
            json!({ "outcome": "passed", "result": { "steps": [] } }),
        )
        .await;
    assert_ne!(s, StatusCode::NO_CONTENT);
    assert!(server.state.job_masks.get(&id).is_some());
    // A secret deleted mid-run, then the server's maskers lost, as after a restart.
    let res = anna
        .web
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/secrets/GONE_TOKEN",
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    server.state.job_masks.forget(&id);
    let (s, _) = runner
        .post(
            &format!("/runner/jobs/{id}/logs"),
            json!({ "lines": ["kept: kept-value-123"] }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let stored: Vec<String> = server
        .state
        .store
        .log_lines(&id, 0, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, l, _)| l)
        .collect();
    assert_eq!(stored, ["kept: ***"]);
}

/// HAL-2364: the migration gives every account secret that existed before it every repository
/// its account owned then, so nothing that ran stops running.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn account_secrets_from_before_reach_every_repository_their_account_owned() {
    let (server, _key) = keeps_secrets().await;
    let anna = account(&server, "anna").await;
    let res = anna
        .web
        .post(
            "/api/v1/repos",
            json!({ "name": "site", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let bob = server.sign_up("bob").await;
    let res = bob
        .post(
            "/api/v1/repos",
            json!({ "name": "x", "visibility": "public" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    set_account_secret(&anna, "NPM_TOKEN", "account-npm-value", &[]).await;
    // Back to before the secret-reach migration, which drops every reach, then forward again.
    // Later migrations sit on top of it, so roll back until it is the one undone.
    loop {
        let applied = server.state.store.applied_migrations().await.unwrap();
        if !applied.iter().any(|n| n.contains("secret_reach")) {
            break;
        }
        server.state.store.migrate_down(1).await.unwrap();
    }
    server.state.store.migrate().await.unwrap();
    let list: Value = anna
        .web
        .get("/api/v1/user/secrets")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        list["items"][0]["repositories"],
        json!(["anna/app", "anna/site"]),
        "{list}"
    );
}
