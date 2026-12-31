//! HAL-1611: runs of .lorx/ci.yml on the server: started by pushes and by hand, jobs queued as
//! what they need passes, leased with heartbeats, requeued when a lease runs out, cancelled
//! and run again; logs kept per job; private repositories' runs private. HAL-2145: a run fails
//! fast unless its workflow says `fail_fast: false`.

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

/// The runners these tests lease as, by name: each is registered on anna's account the first
/// time it is asked for (a lease needs a runner that exists). Keyed by anna's id as well as the
/// name, because every test has its own server and database: a runner registered in one test does
/// not exist in another's, even though the tests share this process.
static RUNNERS: std::sync::Mutex<std::collections::BTreeMap<(String, String), String>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The id of the runner the tests call `name`, in `store`'s database.
async fn rid(store: &lorx_db::Store, name: &str) -> String {
    runner_named(store, name).await
}

async fn runner_named(store: &lorx_db::Store, name: &str) -> String {
    let anna = store.user_by_username("anna").await.unwrap().expect("anna");
    let key = (anna.id.clone(), name.to_owned());
    if let Some(id) = RUNNERS.lock().unwrap().get(&key) {
        return id.clone();
    }
    let scope = lorx_db::RunnerScope::Account {
        owner_id: anna.id.clone(),
    };
    let token = lorx_db::new_id();
    store
        .create_runner_registration(
            &scope,
            &anna.id,
            &token,
            Utc::now() + chrono::Duration::hours(1),
        )
        .await
        .unwrap();
    let r = store
        .redeem_runner_registration(
            &token,
            lorx_db::NewRunner {
                name: name.to_owned(),
                labels: vec!["prod".into(), "linux".into()],
                os: "linux".into(),
                arch: "x64".into(),
                version: "test".into(),
                credential_hash: lorx_db::new_id(),
            },
        )
        .await
        .unwrap()
        .expect("registered");
    RUNNERS.lock().unwrap().insert(key, r.id.clone());
    r.id
}

/// Leases the next job from anna/app for `runner`, as a runner serving her account would, under
/// a fresh job token.
async fn lease(
    store: &lorx_db::Store,
    runner: &str,
    labels: &[String],
    lease_for: chrono::Duration,
) -> Result<Option<lorx_db::Leased>, lorx_db::Error> {
    let id = runner_named(store, runner).await;
    let repo = store.repo_by_slug("anna", "app").await?.expect("anna/app");
    store
        .lease_job(&id, labels, &[repo.id], lease_for, &lorx_db::new_id())
        .await
}

/// Leases whatever is queued for a runner with `labels`, and finishes it `status`.
async fn take(f: &Fixture, runner: &str, labels: &[&str], status: JobStatus) -> Option<String> {
    let labels: Vec<String> = labels.iter().map(|l| l.to_string()).collect();
    let leased = lease(
        &f.server.state.store,
        runner,
        &labels,
        chrono::Duration::seconds(60),
    )
    .await
    .unwrap()?;
    assert!(
        f.server
            .state
            .store
            .finish_job(
                &leased.job.id,
                &rid(&f.server.state.store, runner).await,
                status,
                r#"{"steps":[]}"#
            )
            .await
            .unwrap()
    );
    Some(leased.job.key)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_runs_the_workflow_in_levels_and_kept_going_failures_stop_only_what_depends_on_them()
{
    require_git();
    let f = fixture("private").await;
    let ci = format!("fail_fast: false\n{CI}");
    let sha = f.commit(&[(".lorx/ci.yml", &ci), ("docs/a.md", "a\n")], "start");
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

    // What a list needs to draw a run: its title, its jobs by level, what was left out and why.
    let second = &runs["items"][0];
    assert_eq!(second["title"], "code only");
    assert_eq!(second["source"]["kind"], "push");
    assert_eq!(second["left_out"][0]["job"], "docs");
    let reason = second["left_out"][0]["reason"].as_str().unwrap();
    assert!(reason.starts_with("nothing changed under"), "{reason}");
    let summary: Vec<&str> = second["jobs_summary"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        summary, keys,
        "the summary is the run's jobs, in plan order"
    );
    assert!(second["steps"].as_u64().unwrap() >= summary.len() as u64);
    assert_eq!(second["steps_cached"], 0);
    // The first push changed everything, so it left nothing out.
    assert_eq!(runs["items"][1]["left_out"], json!([]));
    assert_eq!(runs["items"][1]["title"], "start");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_workflow_no_run_and_a_broken_one_says_where() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[("README.md", "hi\n")], "no ci");
    f.push();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(f.runs().await["items"].as_array().unwrap().len(), 0);

    // Leading blank lines and a comment: the problem's line is still the file's own.
    f.commit(
        &[(
            ".lorx/ci.yml",
            "\n# CI\n\na:\n  needs: [nope]\n  run: echo\n",
        )],
        "broken ci",
    );
    f.push();
    let run = f.run(1).await;
    assert_eq!(run["status"], "error");
    assert_eq!(run["jobs"].as_array().unwrap().len(), 0);
    assert_eq!(run["problems"][0]["line"], 5);
    assert_eq!(run["problems"][0]["file"], ".lorx/ci.yml");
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
        let leased = lease(store, &format!("r{attempt}"), &[], short)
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
                    &rid(store, &format!("r{attempt}")).await,
                    chrono::Duration::seconds(60)
                )
                .await
                .unwrap()
        );
        assert!(
            !store
                .finish_job(
                    &leased.job.id,
                    &rid(store, &format!("r{attempt}")).await,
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
    let started: Value = res.json().await.unwrap();
    assert_eq!(started["items"].as_array().unwrap().len(), 1);
    let run = started["items"][0].clone();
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
    let leased = lease(store, "r1", &[], chrono::Duration::seconds(60))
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
            .heartbeat_job(
                &leased.job.id,
                &rid(store, "r1").await,
                chrono::Duration::seconds(60)
            )
            .await
            .unwrap()
    );
}

/// The counts and keys come from what the runner reported, and a commit's message stays with
/// those who may read the code.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_counts_its_cached_steps_and_keeps_its_title_from_a_runs_only_token() {
    require_git();
    let f = fixture("private").await;
    f.commit(
        &[(".lorx/ci.yml", "a: echo a\nb: echo b\n")],
        "secret plans",
    );
    f.push();
    f.run(1).await;
    let store = &f.server.state.store;
    for outcome in ["cached", "passed"] {
        let leased = lease(store, "r1", &[], chrono::Duration::seconds(60))
            .await
            .unwrap()
            .unwrap();
        let status = JobStatus::parse(outcome);
        let result =
            json!({ "steps": [{ "name": "x", "key": "k1", "outcome": outcome, "seconds": 1.0 }] });
        assert!(
            store
                .finish_job(
                    &leased.job.id,
                    &rid(store, "r1").await,
                    status,
                    &result.to_string()
                )
                .await
                .unwrap()
        );
    }
    let run = f.run_now(1).await;
    assert_eq!(run["steps"], 2, "{run}");
    assert_eq!(run["steps_cached"], 1);
    assert_eq!(run["title"], "secret plans");
    for j in run["jobs"].as_array().unwrap() {
        assert_eq!(j["steps"][0]["key"], "k1");
    }

    let res = f
        .anna
        .post("/api/v1/user/tokens", json!({ "name": "runs", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "runs": "read" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let list: Value = reqwest::Client::new()
        .get(format!(
            "{}/api/v1/repos/anna/app/runs",
            f.server.base_url()
        ))
        .bearer_auth(secret)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list["items"][0]["number"], 1, "{list}");
    assert_eq!(list["items"][0]["title"], Value::Null);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_stops_the_rest_of_its_run() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", CI), ("docs/a.md", "a\n")], "start");
    f.push();
    f.run(1).await;
    let store = &f.server.state.store;
    assert_eq!(
        take(&f, "r1", &[], JobStatus::Passed).await.as_deref(),
        Some("lint")
    );
    // r1 is running test (os=linux) when r2's test (os=macos) fails.
    let running = lease(store, "r1", &[], chrono::Duration::seconds(60))
        .await
        .unwrap()
        .expect("test (os=linux) is queued");
    assert_eq!(running.job.key, "test (os=linux)");
    assert_eq!(
        take(&f, "r2", &[], JobStatus::Failed).await.as_deref(),
        Some("test (os=macos)")
    );

    // The run is over: the running job is cancelled, and nothing queued or waiting runs.
    let run = f.run_now(1).await;
    assert_eq!(run["status"], "failed");
    assert!(run["finished_at"].is_string());
    assert_eq!(
        statuses(&run),
        pairs(&[
            ("lint", "passed"),
            ("test (os=linux)", "cancelled"),
            ("test (os=macos)", "failed"),
            ("docs", "not_run"),
            ("deploy", "not_run"),
        ])
    );
    assert_eq!(
        run["jobs"][1]["error"],
        "stopped: the run failed: test (os=macos) failed"
    );
    assert_eq!(
        run["jobs"][3]["error"],
        "the run failed: test (os=macos) failed"
    );
    assert_eq!(
        run["jobs"][4]["error"],
        "the run failed: test (os=macos) failed"
    );
    // r1 learns at its next heartbeat that the job is no longer its to run, and its result
    // changes nothing.
    assert!(
        !store
            .heartbeat_job(
                &running.job.id,
                &rid(store, "r1").await,
                chrono::Duration::seconds(60)
            )
            .await
            .unwrap()
    );
    assert!(
        !store
            .finish_job(
                &running.job.id,
                &rid(store, "r1").await,
                JobStatus::Passed,
                "{}"
            )
            .await
            .unwrap()
    );
    assert_eq!(take(&f, "r1", &["prod"], JobStatus::Passed).await, None);

    // Run again, failed jobs only: everything the failure stopped comes back with it.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/runs/1/rerun",
            json!({ "failed_only": true }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let run: Value = res.json().await.unwrap();
    assert_eq!(
        statuses(&run),
        pairs(&[
            ("lint", "passed"),
            ("test (os=linux)", "queued"),
            ("test (os=macos)", "queued"),
            ("docs", "queued"),
            ("deploy", "waiting"),
        ])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fail_fast_takes_only_true_or_false() {
    require_git();
    let f = fixture("private").await;
    f.commit(
        &[(".lorx/ci.yml", "fail_fast: sometimes\nlint: echo\n")],
        "start",
    );
    f.push();
    let run = f.run(1).await;
    assert_eq!(run["status"], "error");
    let problems = run["problems"].to_string();
    assert!(
        problems.contains("“fail_fast” is a workflow setting, not a job"),
        "{problems}"
    );
}

fn new_run(repo_id: &str, jobs: Vec<lorx_db::NewRunJob>) -> lorx_db::NewRun {
    lorx_db::NewRun {
        repo_id: repo_id.to_owned(),
        workflow: ".lorx/ci.yml".into(),
        trigger: "manual".into(),
        trigger_detail: "{}".into(),
        actor_id: None,
        commit_sha: "0".repeat(40),
        branch: Some("main".into()),
        problems: "[]".into(),
        keep_going: false,
        jobs,
    }
}

fn job(key: &str, level: i32, needs: &[&str], labels: &[&str]) -> lorx_db::NewRunJob {
    lorx_db::NewRunJob {
        key: key.into(),
        job: key.into(),
        level,
        needs: needs.iter().map(|n| n.to_string()).collect(),
        spec: "{}".into(),
        labels: labels.iter().map(|l| l.to_string()).collect(),
    }
}

async fn repo_id(f: &Fixture) -> String {
    f.server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap()
        .id
}

/// Two jobs of one run finishing at the same moment still let what needs both start, and
/// runs created at once are numbered apart, and log lines written at once are all kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn what_happens_at_once_is_neither_lost_nor_stuck() {
    require_git();
    let f = fixture("private").await;
    let repo = repo_id(&f).await;
    let store = f.server.state.store.clone();

    for round in 0..10 {
        let run = store
            .create_run(new_run(
                &repo,
                vec![
                    job("a", 1, &[], &[]),
                    job("b", 1, &[], &[]),
                    job("c", 2, &["a", "b"], &[]),
                ],
            ))
            .await
            .unwrap();
        let x = lease(&store, "r1", &[], chrono::Duration::seconds(60))
            .await
            .unwrap()
            .unwrap();
        let y = lease(&store, "r2", &[], chrono::Duration::seconds(60))
            .await
            .unwrap()
            .unwrap();
        let (s1, s2) = (store.clone(), store.clone());
        let (a, b) = tokio::join!(
            async move {
                s1.finish_job(&x.job.id, &rid(&s1, "r1").await, JobStatus::Passed, "{}")
                    .await
            },
            async move {
                s2.finish_job(&y.job.id, &rid(&s2, "r2").await, JobStatus::Passed, "{}")
                    .await
            },
        );
        assert!(a.unwrap() && b.unwrap());
        let jobs = store.run_jobs(&run.id).await.unwrap();
        assert_eq!(
            jobs[2].status,
            JobStatus::Queued,
            "round {round}: c must be queued"
        );
        let c = lease(&store, "r1", &[], chrono::Duration::seconds(60))
            .await
            .unwrap()
            .unwrap();
        assert!(
            store
                .finish_job(&c.job.id, &rid(&store, "r1").await, JobStatus::Passed, "{}")
                .await
                .unwrap()
        );
        assert_eq!(
            store.run_by_id(&run.id).await.unwrap().unwrap().status,
            "passed"
        );
    }

    // Runs created at once: distinct numbers, none refused.
    let made = futures_util::future::join_all((0..8).map(|_| {
        let s = store.clone();
        let r = repo.clone();
        async move { s.create_run(new_run(&r, vec![job("x", 1, &[], &[])])).await }
    }))
    .await;
    let mut numbers: Vec<i64> = made.into_iter().map(|r| r.unwrap().number).collect();
    numbers.sort();
    numbers.dedup();
    assert_eq!(numbers.len(), 8, "{numbers:?}");

    // Log lines written at once: every one kept, numbered in order.
    let leased = lease(&store, "r9", &[], chrono::Duration::seconds(60))
        .await
        .unwrap()
        .unwrap();
    let writes = futures_util::future::join_all((0..8).map(|i| {
        let s = store.clone();
        let id = leased.job.id.clone();
        async move { s.append_log(&id, &[format!("line {i}")]).await }
    }))
    .await;
    assert!(writes.iter().all(Result::is_ok), "{writes:?}");
    let lines = store.log_lines(&leased.job.id, 0, 100).await.unwrap();
    assert_eq!(
        lines.iter().map(|l| l.0).collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
}

/// Jobs waiting for a label no runner has do not hide the jobs behind them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jobs_for_a_missing_label_never_starve_the_rest() {
    require_git();
    let f = fixture("private").await;
    let repo = repo_id(&f).await;
    let store = &f.server.state.store;
    let gpu: Vec<lorx_db::NewRunJob> = (0..250)
        .map(|i| job(&format!("gpu{i}"), 1, &[], &["gpu"]))
        .collect();
    store.create_run(new_run(&repo, gpu)).await.unwrap();
    store
        .create_run(new_run(&repo, vec![job("plain", 1, &[], &[])]))
        .await
        .unwrap();
    let leased = lease(store, "r1", &[], chrono::Duration::seconds(60))
        .await
        .unwrap();
    assert_eq!(leased.map(|l| l.job.key).as_deref(), Some("plain"));
}

/// Every file in .lorx/actions/ is a workflow: a push runs each, as its own run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_workflow_in_lorx_actions_runs_on_its_own() {
    require_git();
    let f = fixture("private").await;
    f.commit(
        &[
            (
                ".lorx/actions/ci.yml",
                "lint: echo lint\ntest:\n  needs: [lint]\n  run: echo test\n",
            ),
            (
                ".lorx/actions/docs.yml",
                "build:\n  paths: [docs/**]\n  run: echo docs\n",
            ),
            (
                ".lorx/actions/nightly.yml",
                "audit:\n  on: schedule 0 3 * * *\n  run: cargo audit\n",
            ),
            // Not a workflow: other configuration under .lorx/ is left alone.
            (".lorx/review.yml", "anything: here\n"),
            ("docs/a.md", "a\n"),
        ],
        "workflows",
    );
    f.push();
    let first = f.run(1).await;
    let second = f.run(2).await;
    let mut by_workflow: Vec<(String, Vec<String>)> = [first, second]
        .iter()
        .map(|r| {
            (
                r["workflow"].as_str().unwrap().to_owned(),
                statuses(r).into_iter().map(|(k, _)| k).collect(),
            )
        })
        .collect();
    by_workflow.sort();
    assert_eq!(
        by_workflow,
        vec![
            ("ci".to_owned(), vec!["lint".to_owned(), "test".to_owned()]),
            ("docs".to_owned(), vec!["build".to_owned()]),
        ]
    );
    // nightly is scheduled: no run on a push, and no third run.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(f.runs().await["items"].as_array().unwrap().len(), 2);

    // A later push that does not touch docs/ runs ci only.
    f.commit(&[("src.txt", "x\n")], "code");
    f.push();
    let third = f.run(3).await;
    assert_eq!(third["workflow"], "ci");
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(f.runs().await["items"].as_array().unwrap().len(), 3);

    // By hand: one workflow, or a job anywhere by name, or workflow:job.
    let started: Value = f
        .anna
        .post(
            "/api/v1/repos/anna/app/runs",
            json!({ "workflow": "nightly" }),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(started["items"][0]["workflow"], "nightly");
    assert_eq!(started["items"][0]["jobs"][0]["key"], "audit");
    let started: Value = f
        .anna
        .post(
            "/api/v1/repos/anna/app/runs",
            json!({ "jobs": ["docs:build", "test"] }),
        )
        .await
        .json()
        .await
        .unwrap();
    let mut made: Vec<String> = started["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["workflow"].as_str().unwrap().to_owned())
        .collect();
    made.sort();
    assert_eq!(made, ["ci", "docs"]);
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/runs", json!({ "workflow": "nope" }))
        .await;
    assert_eq!(res.status(), 422);
    // A job of another workflow than the one asked for is refused.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/runs",
            json!({ "workflow": "ci", "jobs": ["docs:build"] }),
        )
        .await;
    assert_eq!(res.status(), 422);
}

/// HAL-2338: a review compares a branch with where it left the default branch, push after push,
/// so undoing one of the branch's own unmerged changes is never read as breaking anything. The
/// default branch is still reviewed push by push.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_is_reviewed_against_where_it_left_main_and_main_against_its_last_push() {
    require_git();
    let f = fixture("private").await;
    let ci = "check: echo hi\n";
    let root = f.commit(&[(".lorx/ci.yml", ci), ("a.txt", "1\n")], "start");
    f.push();
    let run = f.run(1).await;
    assert_eq!(run["base"], Value::Null, "the default branch's first push");

    // Two pushes to a feature branch: both compare with `root`, where it left main.
    f.work.run(&["switch", "-q", "-c", "feature"]);
    let first = f.commit(&[("a.txt", "2\n")], "feature one");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    assert_eq!(f.run(2).await["base"], root.as_str());
    let second = f.commit(&[("a.txt", "1\n")], "feature two: undo one");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let run = f.run(3).await;
    assert_eq!(run["commit"], second.as_str());
    assert_ne!(
        run["base"],
        first.as_str(),
        "not the branch's own previous push"
    );
    assert_eq!(run["base"], root.as_str());

    // The default branch: each push against the one before.
    f.work.run(&["switch", "-q", "main"]);
    f.commit(&[("b.txt", "1\n")], "main two");
    f.push();
    assert_eq!(f.run(4).await["base"], root.as_str());
}

/// Every run of the repository, oldest first, as (number, trigger, commit).
async fn all_runs(f: &Fixture) -> Vec<(i64, String, String)> {
    let mut out: Vec<(i64, String, String)> = f.runs().await["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["number"].as_i64().unwrap(),
                r["trigger"].as_str().unwrap().to_owned(),
                r["commit"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    out.sort();
    out
}

/// Waits until the repository has `n` runs, then a moment more, so a run that should not start
/// would have.
async fn settle_at(f: &Fixture, n: usize) -> Vec<(i64, String, String)> {
    for _ in 0..100 {
        if all_runs(f).await.len() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    all_runs(f).await
}

async fn open_cr(f: &Fixture, head: &str) {
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": head, "title": "The change", "body": "why" }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
}

/// HAL-1737: a change request whose head already ran in full on its push starts nothing more,
/// and each push to its branch starts one run, not two.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_request_runs_once_with_its_pushes_not_twice() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", "check: echo hi\n")], "start");
    f.push();
    f.work.run(&["switch", "-q", "-c", "feature"]);
    let one = f.commit(&[("a.txt", "1\n")], "one");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    assert_eq!(settle_at(&f, 2).await.len(), 2);
    // Opened on a head its push already ran in full: nothing new.
    open_cr(&f, "feature").await;
    let runs = settle_at(&f, 2).await;
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert_eq!(runs[1], (2, "push".into(), one));
    // A push to the request's branch: one run.
    let two = f.commit(&[("a.txt", "2\n")], "two");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let runs = settle_at(&f, 3).await;
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!(runs[2], (3, "push".into(), two));
}

/// A job its branch's last push left out (nothing under its paths changed in that push) still
/// runs for the request, judged against the request's whole change, in a run of its own that
/// compares, in review, with where the request left main.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_request_runs_what_its_whole_change_needs() {
    require_git();
    let f = fixture("private").await;
    let root = f.commit(
        &[(
            ".lorx/ci.yml",
            "check: echo hi\ndocs:\n  paths: [docs/**]\n  run: echo docs\n",
        )],
        "start",
    );
    f.push();
    f.work.run(&["switch", "-q", "-c", "feature"]);
    f.commit(&[("docs/guide.md", "1\n")], "docs");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let head = f.commit(&[("src.txt", "1\n")], "code");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let runs = settle_at(&f, 3).await;
    assert_eq!(runs.len(), 3, "{runs:?}");
    // The last push changed only src.txt: its run has `check`, not `docs`.
    let pushed = f.run(3).await;
    let keys: Vec<&str> = pushed["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["check"]);

    open_cr(&f, "feature").await;
    let runs = settle_at(&f, 4).await;
    assert_eq!(runs.len(), 4, "{runs:?}");
    let run = f.run(4).await;
    assert_eq!(run["trigger"], "change_request");
    assert_eq!(run["commit"], head.as_str());
    assert_eq!(run["branch"], "feature");
    assert_eq!(run["base"], root.as_str(), "where the request left main");
    let mut keys: Vec<&str> = run["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["key"].as_str().unwrap())
        .collect();
    keys.sort();
    assert_eq!(keys, ["check", "docs"]);

    // Retitling the request, which updates it, starts nothing more.
    let res = f
        .anna
        .send(
            reqwest::Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "title": "A better title" })),
        )
        .await;
    assert!(res.status().is_success(), "{}", res.status());
    assert_eq!(settle_at(&f, 4).await.len(), 4);
}

/// A request moved to another base plans again, against its new merge base: the run it already
/// has at that head was judged against the old one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_request_moved_to_another_base_runs_against_it() {
    require_git();
    let f = fixture("private").await;
    f.commit(&[(".lorx/ci.yml", "check: echo hi\n")], "start");
    f.push();
    // `release` branches off main one commit later.
    let release = f.commit(&[("r.txt", "1\n")], "release point");
    f.work.run(&["push", "-q", "origin", "HEAD:release"]);
    f.work.run(&["switch", "-q", "-c", "feature"]);
    f.commit(&[("docs/a.md", "1\n")], "feature");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let before = settle_at(&f, 3).await.len();
    open_cr(&f, "feature").await;
    let after_open = settle_at(&f, before).await.len();
    let res = f
        .anna
        .send(
            reqwest::Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "base": "release" })),
        )
        .await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    let runs = settle_at(&f, after_open + 1).await;
    assert_eq!(runs.len(), after_open + 1, "{runs:?}");
    let run = f.run(runs.last().unwrap().0).await;
    assert_eq!(run["trigger"], "change_request");
    assert_eq!(
        run["base"],
        release.as_str(),
        "where the request now leaves release"
    );
}

/// An update written for a head the request has since moved past starts nothing. This checks
/// the outcome, not the guard on its own: here the push's own update has already started the
/// request's run at the new head, so the stale one would find it covered either way. The race
/// the guard is for (a stale update handled before the push that moved the head) needs one
/// consumer held back mid-stream, which these tests cannot do; the guard compares the event's
/// `head_sha` with the request's head (`actions::handle_change_request`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_update_for_an_old_head_starts_nothing() {
    require_git();
    let f = fixture("private").await;
    f.commit(
        &[(
            ".lorx/ci.yml",
            "check: echo hi\ndocs:\n  paths: [docs/**]\n  run: echo docs\n",
        )],
        "start",
    );
    f.push();
    f.work.run(&["switch", "-q", "-c", "feature"]);
    let old = f.commit(&[("docs/a.md", "1\n")], "one");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    open_cr(&f, "feature").await;
    let settled = settle_at(&f, 2).await.len();
    // The head moves on; then an update arrives that still names the old head.
    f.commit(&[("src.txt", "1\n")], "two");
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let after_push = settle_at(&f, settled + 1).await.len();
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let stale = lorx_core::Event::ChangeRequestUpdated {
        repo: lorx_core::RepoSlug {
            owner: "anna".into(),
            name: "app".into(),
        },
        number: 1,
        head: "feature".into(),
        base: "main".into(),
        head_sha: Some(old),
    };
    f.server
        .state
        .store
        .append_events(vec![lorx_db::NewEvent {
            kind: stale.kind().to_owned(),
            repo_id: Some(repo.id),
            payload: serde_json::to_string(&stale).unwrap(),
        }])
        .await
        .unwrap();
    let runs = settle_at(&f, after_push).await;
    assert_eq!(runs.len(), after_push, "{runs:?}");
}
