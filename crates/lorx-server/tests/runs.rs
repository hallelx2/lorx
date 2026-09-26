//! HAL-1611: runs of .lorx/ci.yml on the server: started by pushes and by hand, jobs queued as
//! what they need passes, leased with heartbeats, requeued when a lease runs out, cancelled
//! and run again; logs kept per job; private repositories' runs private.

use std::time::Duration;

use chrono::Utc;
use lorx_db::JobStatus;
use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

async fn fixture(visibility: &str) -> Fixture {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": visibility }),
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
    fn commit(&self, files: &[(&str, &str)], message: &str) -> String {
        for (path, text) in files {
            let p = self.work.dir().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        self.work.run(&["add", "-A"]);
        self.work.run(&["commit", "-qm", message]);
        self.work.run(&["rev-parse", "HEAD"])
    }

    fn push(&self) {
        self.work.run(&["push", "-q", "origin", "HEAD:main"]);
    }

    async fn runs(&self) -> Value {
        let res = self.anna.get("/api/v1/repos/anna/app/runs").await;
        assert_eq!(res.status(), 200);
        res.json().await.unwrap()
    }

    /// Waits for run `n` to exist (runs start off the event outbox, a moment after a push).
    async fn run(&self, n: i64) -> Value {
        for _ in 0..100 {
            let res = self
                .anna
                .get(&format!("/api/v1/repos/anna/app/runs/{n}"))
                .await;
            if res.status() == 200 {
                return res.json().await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("run {n} never started");
    }

    async fn run_now(&self, n: i64) -> Value {
        self.anna
            .get(&format!("/api/v1/repos/anna/app/runs/{n}"))
            .await
            .json()
            .await
            .unwrap()
    }
}

fn statuses(run: &Value) -> Vec<(String, String)> {
    run["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| {
            (
                j["key"].as_str().unwrap().to_owned(),
                j["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

const CI: &str = "\
lint: echo lint
test:
  needs: [lint]
  matrix:
    os: [linux, macos]
  run: cargo test
docs:
  needs: [lint]
  paths: [docs/**]
  run: echo docs
deploy:
  needs: [test]
  runner: prod
  run: echo deploy
";

/// Leases whatever is queued for a runner with `labels`, and finishes it `status`.
async fn take(f: &Fixture, runner: &str, labels: &[&str], status: JobStatus) -> Option<String> {
    let labels: Vec<String> = labels.iter().map(|l| l.to_string()).collect();
    let leased = f
        .server
        .state
        .store
        .lease_job(runner, &labels, chrono::Duration::seconds(60))
        .await
        .unwrap()?;
    assert!(
        f.server
            .state
            .store
            .finish_job(&leased.job.id, runner, status, r#"{"steps":[]}"#)
            .await
            .unwrap()
    );
    Some(leased.job.key)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_runs_the_workflow_in_levels_and_failures_stop_what_depends_on_them() {
    require_git();
    let f = fixture("private").await;
    let sha = f.commit(&[(".lorx/ci.yml", CI), ("docs/a.md", "a\n")], "start");
    f.push();

    let run = f.run(1).await;
    assert_eq!(run["trigger"], "push");
    assert_eq!(run["commit"], sha);
    assert_eq!(run["branch"], "main");
    assert_eq!(run["status"], "queued");
    // A new branch counts everything as changed: docs runs too.
    assert_eq!(
        statuses(&run),
        pairs(&[
            ("lint", "queued"),
            ("test (os=linux)", "waiting"),
            ("test (os=macos)", "waiting"),
            ("docs", "waiting"),
            ("deploy", "waiting"),
        ])
    );

    // A runner without labels takes lint; its pass queues the next level.
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Passed).await.as_deref(),
        Some("lint")
    );
    let run = f.run_now(1).await;
    assert_eq!(run["status"], "running");
    assert_eq!(statuses(&run)[1].1, "queued");
    assert_eq!(statuses(&run)[3], ("docs".into(), "queued".into()));

    // test (os=linux) fails: deploy, which needs every test, will not run; docs still does.
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Failed).await.as_deref(),
        Some("test (os=linux)")
    );
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Passed).await.as_deref(),
        Some("test (os=macos)")
    );
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Passed).await.as_deref(),
        Some("docs")
    );
    // Nothing is left for a runner, labelled or not.
    assert_eq!(take(&f, "r1", &["prod"], JobStatus::Passed).await, None);
    let run = f.run_now(1).await;
    assert_eq!(run["status"], "failed");
    assert_eq!(statuses(&run)[4], ("deploy".into(), "not_run".into()));
    assert_eq!(run["jobs"][4]["error"], "a job it needs did not pass");
    assert!(run["finished_at"].is_string());

    // Run it again, failed jobs only: lint and docs stay passed.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/runs/1/rerun",
            json!({ "failed_only": true }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let run: Value = res.json().await.unwrap();
    assert_eq!(run["attempt"], 2);
    assert_eq!(
        statuses(&run),
        pairs(&[
            ("lint", "passed"),
            ("test (os=linux)", "queued"),
            ("test (os=macos)", "passed"),
            ("docs", "passed"),
            ("deploy", "waiting"),
        ])
    );
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Passed).await.as_deref(),
        Some("test (os=linux)")
    );
    // deploy asks for a runner labelled prod: an unlabelled one does not get it.
    assert_eq!(take(&f, "r1", &[], JobStatus::Passed).await, None);
    assert_eq!(
        take(&f, "r2", &["prod", "linux"], JobStatus::Passed)
            .await
            .as_deref(),
        Some("deploy")
    );
    assert_eq!(f.run_now(1).await["status"], "passed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn later_pushes_run_only_what_they_change() {
    require_git();
    let f = fixture("private").await;
    f.commit(
        &[
            (".lorx/ci.yml", CI),
            ("docs/a.md", "a\n"),
            ("src/lib.rs", "\n"),
        ],
        "start",
    );
    f.push();
    f.run(1).await;
    f.commit(&[("src/lib.rs", "// changed\n")], "code only");
    f.push();
    let run = f.run(2).await;
    let keys: Vec<String> = statuses(&run).into_iter().map(|(k, _)| k).collect();
    assert!(!keys.contains(&"docs".to_owned()), "{keys:?}");
    assert!(keys.contains(&"lint".to_owned()));
    // The list, newest first.
    let runs = f.runs().await;
    let numbers: Vec<i64> = runs["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["number"].as_i64().unwrap())
        .collect();
    assert_eq!(numbers, [2, 1]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_workflow_no_run_and_a_broken_one_says_where() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[("README.md", "hi\n")], "no ci");
    f.push();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(f.runs().await["items"].as_array().unwrap().len(), 0);

    f.commit(
        &[(".lorx/ci.yml", "a:\n  needs: [nope]\n  run: echo\n")],
        "broken ci",
    );
    f.push();
    let run = f.run(1).await;
    assert_eq!(run["status"], "error");
    assert_eq!(run["jobs"].as_array().unwrap().len(), 0);
    assert_eq!(run["problems"][0]["line"], 2);
    assert_eq!(
        run["problems"][0]["message"],
        "a needs “nope”, which isn't a job in this file."
    );
    // It cannot be run again as it is.
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/runs/1/rerun", json!({}))
        .await;
    assert_eq!(res.status(), 409);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lease_that_runs_out_goes_back_to_the_queue_three_times_then_fails() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", "only: echo\n")], "start");
    f.push();
    f.run(1).await;
    let store = &f.server.state.store;
    let short = chrono::Duration::milliseconds(-1);
    for attempt in 1..=3 {
        let leased = store
            .lease_job(&format!("r{attempt}"), &[], short)
            .await
            .unwrap()
            .expect("queued again");
        assert_eq!(leased.job.attempt, attempt);
        // A heartbeat from the runner that lost it does not revive it once it is requeued.
        store.requeue_expired(Utc::now()).await.unwrap();
        assert!(
            !store
                .heartbeat_job(
                    &leased.job.id,
                    &format!("r{attempt}"),
                    chrono::Duration::seconds(60)
                )
                .await
                .unwrap()
        );
        assert!(
            !store
                .finish_job(
                    &leased.job.id,
                    &format!("r{attempt}"),
                    JobStatus::Passed,
                    "{}"
                )
                .await
                .unwrap()
        );
    }
    let run = f.run_now(1).await;
    assert_eq!(statuses(&run), pairs(&[("only", "failed")]));
    assert!(
        run["jobs"][0]["error"]
            .as_str()
            .unwrap()
            .contains("stopped answering")
    );
    let job = run["jobs"][0]["id"].as_str().unwrap().to_owned();
    let log: Value = f
        .anna
        .get(&format!("/api/v1/repos/anna/app/runs/1/jobs/{job}/log"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(log["lines"].as_array().unwrap().len(), 3, "{log}");
    assert_eq!(log["finished"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn by_hand_cancel_and_logs() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", CI)], "start");
    f.push();
    f.run(1).await;

    // By hand: the jobs named and what they need.
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/runs", json!({ "jobs": ["test"] }))
        .await;
    assert_eq!(res.status(), 201);
    let run: Value = res.json().await.unwrap();
    assert_eq!(run["number"], 2);
    assert_eq!(run["trigger"], "manual");
    assert_eq!(run["actor"], "anna");
    let keys: Vec<String> = statuses(&run).into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["lint", "test (os=linux)", "test (os=macos)"]);
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/runs", json!({ "jobs": ["nope"] }))
        .await;
    assert_eq!(res.status(), 422);
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/runs", json!({ "ref": "no-such" }))
        .await;
    assert_eq!(res.status(), 422);

    // Logs, from a point on.
    let store = &f.server.state.store;
    let leased = store
        .lease_job("r1", &[], chrono::Duration::seconds(60))
        .await
        .unwrap()
        .unwrap();
    store
        .append_log(&leased.job.id, &["one".into(), "two".into()])
        .await
        .unwrap();
    store
        .append_log(&leased.job.id, &["three".into()])
        .await
        .unwrap();
    let path = |after: i64| {
        format!(
            "/api/v1/repos/anna/app/runs/{}/jobs/{}/log?after={after}",
            leased.run.number, leased.job.id
        )
    };
    let log: Value = f.anna.get(&path(0)).await.json().await.unwrap();
    assert_eq!(
        log["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["line"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    assert_eq!(log["finished"], false);
    let log: Value = f.anna.get(&path(2)).await.json().await.unwrap();
    assert_eq!(log["lines"][0]["line"], "three");

    // Cancelling stops it all, and a runner hearing back is told to stop.
    let res = f
        .anna
        .post(
            &format!("/api/v1/repos/anna/app/runs/{}/cancel", leased.run.number),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200);
    let run: Value = res.json().await.unwrap();
    assert_eq!(run["status"], "cancelled");
    assert!(statuses(&run).iter().all(|(_, s)| s == "cancelled"));
    assert!(
        !store
            .heartbeat_job(&leased.job.id, "r1", chrono::Duration::seconds(60))
            .await
            .unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_private_repository_s_runs_are_its_readers_only() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", "a: echo\n")], "start");
    f.push();
    f.run(1).await;
    let tomi = f.server.sign_up("tomi").await;
    for viewer in [&tomi, &f.server.web()] {
        assert_eq!(
            viewer.get("/api/v1/repos/anna/app/runs").await.status(),
            404
        );
        assert_eq!(
            viewer.get("/api/v1/repos/anna/app/runs/1").await.status(),
            404
        );
    }
    // Reading is not running.
    let res = tomi.post("/api/v1/repos/anna/app/runs", json!({})).await;
    assert_eq!(res.status(), 404);
}
