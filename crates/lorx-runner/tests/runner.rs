//! HAL-1612, end to end: the real `lorx-runner` binary, registered against a real server, takes
//! the job a push queued, fetches the commit with the job's token, runs it and reports back.
//! A passing workflow passes with its output in the log; a failing step fails the run; a
//! cancelled run stops mid-step; a runner killed mid-job leaves the job for the next one.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

const RUNNER: &str = env!("CARGO_BIN_EXE_lorx-runner");

struct Fixture {
    server: TestServer,
    web: WebClient,
    work: Git,
}

impl Fixture {
    async fn new() -> Fixture {
        Self::with(|_| {}).await
    }

    /// A fixture whose server's config is adjusted first.
    async fn with(
        configure: impl FnOnce(&mut lorx_server::config::Config) + Send + 'static,
    ) -> Fixture {
        require_git();
        let server = TestServer::builder().configure(configure).start().await;
        let web = server.sign_up("anna").await;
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
        let work = Git::new(server.scratch().join("app"));
        work.run(&["init", "-qb", "main"]);
        let url = server
            .base_url()
            .replacen("http://", &format!("http://x:{secret}@"), 1)
            + "/anna/app.git";
        work.run(&["remote", "add", "origin", &url]);
        Fixture { server, web, work }
    }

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

    /// A registered runner of its own: config and work directories under the scratch dir.
    async fn runner(&self, name: &str) -> Runner {
        let res = self
            .web
            .post("/api/v1/user/runners/registration-token", json!({}))
            .await;
        assert_eq!(res.status(), 201);
        let token = res.json::<Value>().await.unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let home = self.server.scratch().join(format!("runner-{name}"));
        std::fs::create_dir_all(&home).unwrap();
        let r = Runner { home };
        let out = r
            .command()
            .args([
                "register",
                &self.server.base_url(),
                "--name",
                name,
                "--labels",
                "e2e",
            ])
            .env("LORX_RUNNER_TOKEN", &token)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "register: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        r
    }

    async fn run(&self, number: i64) -> Value {
        self.web
            .get(&format!("/api/v1/repos/anna/app/runs/{number}"))
            .await
            .json()
            .await
            .unwrap()
    }

    /// Waits until the run's status is one of `want`.
    async fn wait_for(&self, number: i64, want: &[&str], limit: Duration) -> Value {
        let start = Instant::now();
        loop {
            let run = self.run(number).await;
            if want.iter().any(|w| run["status"] == *w) {
                return run;
            }
            assert!(
                start.elapsed() < limit,
                "run {number} never reached {want:?}: {run}"
            );
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    async fn log(&self, number: i64, job: &str) -> String {
        let log: Value = self
            .web
            .get(&format!(
                "/api/v1/repos/anna/app/runs/{number}/jobs/{job}/log"
            ))
            .await
            .json()
            .await
            .unwrap();
        log["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["line"].as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

struct Runner {
    home: PathBuf,
}

impl Runner {
    fn command(&self) -> Command {
        let mut c = Command::new(RUNNER);
        c.env("LORX_RUNNER_CONFIG", self.home.join("runner.json"))
            .env("LORX_RUNNER_DATA", self.home.join("data"))
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        c
    }

    fn once(&self) -> std::process::Output {
        self.command().args(["run", "--once"]).output().unwrap()
    }

    fn spawn(&self, log: &Path) -> Child {
        self.spawn_with(log, &[])
    }

    fn spawn_with(&self, log: &Path, args: &[&str]) -> Child {
        let f = std::fs::File::create(log).unwrap();
        self.command()
            .args(["run"])
            .args(args)
            .stdout(f.try_clone().unwrap())
            .stderr(f)
            .spawn()
            .unwrap()
    }
}

/// Run `n`'s status once it has finished, and its only job's log.
async fn status_and_log(f: &Fixture, n: i64) -> (Value, String) {
    let run = f
        .wait_for(n, &["passed", "failed"], Duration::from_secs(20))
        .await;
    let job = only_job(&run);
    (run["status"].clone(), f.log(n, &job).await)
}

fn only_job(run: &Value) -> String {
    let jobs = run["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 1, "{run}");
    jobs[0]["id"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pushed_workflow_runs_on_the_runner_and_passes_with_its_log() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[
        ("README.md", "hello from the repo\n"),
        (
            ".lorx/actions/ci.yml",
            "check: cat README.md && echo ran-on-the-runner\n",
        ),
    ]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "runner: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let run = f.wait_for(1, &["passed"], Duration::from_secs(10)).await;
    let job = only_job(&run);
    assert_eq!(run["jobs"][0]["ran_on"], "laptop", "{run}");
    assert_eq!(run["jobs"][0]["steps"][0]["outcome"], "passed", "{run}");
    let log = f.log(1, &job).await;
    // The checkout is the pushed commit, and the step's output reached the server.
    assert!(log.contains("hello from the repo"), "{log}");
    assert!(log.contains("ran-on-the-runner"), "{log}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failing_step_fails_the_run() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "check:\n  steps:\n    - echo before\n    - exit 3\n    - echo never\n",
    )]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = f.wait_for(1, &["failed"], Duration::from_secs(10)).await;
    let job = only_job(&run);
    let log = f.log(1, &job).await;
    assert!(log.contains("before"), "{log}");
    assert!(!log.lines().any(|l| l.trim() == "never"), "{log}");
}

/// Reproduction for #170: a failed step that printed, and one that printed nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_step_keeps_what_it_printed() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "printed:\n  steps:\n    - name: say then fail\n      run: echo printed-before-fail && exit 7\n",
    )]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = f.wait_for(1, &["failed"], Duration::from_secs(15)).await;
    let job = only_job(&run);
    let log = f.log(1, &job).await;
    eprintln!("printed-then-fail log:\n{log}");
    assert!(
        log.contains("printed-before-fail"),
        "the failed step printed, but the log does not have it:\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_step_that_printed_nothing_still_has_its_markers() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "fail_test:\n  steps:\n    - name: this step fails\n      run: exit 1\n",
    )]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = f.wait_for(1, &["failed"], Duration::from_secs(15)).await;
    let job = only_job(&run);
    let log = f.log(1, &job).await;
    eprintln!("quiet-fail log:\n{log}");
    assert!(log.contains("▶ this step fails"), "{log}");
    assert!(log.contains("■ this step fails:"), "{log}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_a_run_stops_the_step_in_progress() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(".lorx/actions/ci.yml", "slow: echo started && sleep 120\n")]);
    let started = Instant::now();
    let handle = tokio::task::spawn_blocking(move || r.once());
    f.wait_for(1, &["running"], Duration::from_secs(20)).await;
    // Wait until the step is under way, then cancel.
    let job = only_job(&f.run(1).await);
    let t = Instant::now();
    while !f.log(1, &job).await.contains("started") {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the step never started"
        );
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let res = f
        .web
        .post("/api/v1/repos/anna/app/runs/1/cancel", json!({}))
        .await;
    assert_eq!(res.status(), 200);
    let out = handle.await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Far short of the 120 seconds the step would have taken.
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "took {:?}",
        started.elapsed()
    );
    let run = f.wait_for(1, &["cancelled"], Duration::from_secs(10)).await;
    assert_eq!(run["status"], "cancelled");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_killed_mid_job_leaves_the_job_for_another() {
    let f = Fixture::new().await;
    let first = f.runner("first").await;
    let second = f.runner("second").await;
    // Long enough to kill it mid-step; short enough for the second runner to finish.
    f.push(&[(
        ".lorx/actions/ci.yml",
        "work: echo working && sleep 4 && echo done-working\n",
    )]);
    let mut child = first.spawn(&f.server.scratch().join("first.log"));
    f.wait_for(1, &["running"], Duration::from_secs(20)).await;
    let job = only_job(&f.run(1).await);
    child.kill().unwrap();
    child.wait().unwrap();
    // Removing the dead runner hands its job back at once (rather than at lease expiry).
    let list: Value = f
        .web
        .get("/api/v1/user/runners")
        .await
        .json()
        .await
        .unwrap();
    let id = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "first")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = f
        .web
        .send(
            reqwest::Method::DELETE,
            &format!("/api/v1/user/runners/{id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), 204);
    let out = tokio::task::spawn_blocking(move || second.once())
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = f.wait_for(1, &["passed"], Duration::from_secs(10)).await;
    assert_eq!(run["jobs"][0]["id"], job.as_str());
    assert_eq!(run["jobs"][0]["ran_on"], "second", "{run}");
    assert_eq!(run["jobs"][0]["attempt"], 2, "{run}");
    assert!(f.log(1, &job).await.contains("done-working"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_idle_exit_it_stops_on_its_own_when_there_is_no_work() {
    let f = Fixture::new().await;
    let r = f.runner("cloud").await;
    let started = Instant::now();
    let out = tokio::task::spawn_blocking(move || {
        r.command()
            .args(["run", "--idle-exit", "3s"])
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    let took = started.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("No job for 3s: stopping."));
    // It leaves the mark a cloud machine's service powers off on.
    let home = f.server.scratch().join("runner-cloud");
    assert!(home.join("data").join("idle-exited").exists());
    // Near the deadline, not a whole long-poll past it.
    assert!(
        took >= Duration::from_secs(3) && took < Duration::from_secs(10),
        "took {took:?}"
    );
}

/// HAL-2212: a job gets the run's base (what a review compares against) as LORX_BASE, fetched
/// beside its own commit: nothing for a default branch's first push, the previous head for a
/// later one, and where a new branch left the default branch.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_gets_the_runs_base_commit_fetched_beside_its_own() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    let ci = "base:\n  steps:\n    - echo \"base=[$LORX_BASE] head=[$LORX_HEAD]\"\n    - test -z \"$LORX_BASE\" || git cat-file -t \"$LORX_BASE\"\n";
    let head = |f: &Fixture| f.work.run(&["rev-parse", "HEAD"]).trim().to_owned();
    let run_once = |r: &Runner| {
        let out = r
            .command()
            .args(["run", "--once", "--disk-min-free", "0"])
            // A base in the runner's own environment, as when Lorx's CI runs this test: a job
            // must get its run's base, or none, never the runner's.
            .env("LORX_BASE", "1111111111111111111111111111111111111111")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };

    // 1. The default branch's first push: nothing to compare against.
    f.push(&[(".lorx/actions/ci.yml", ci), ("a.txt", "1\n")]);
    let first = head(&f);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    tokio::task::block_in_place(|| run_once(&r));
    let (status, log) = status_and_log(&f, 1).await;
    assert_eq!(status, "passed", "{log}");
    assert!(log.contains(&format!("base=[] head=[{first}]")), "{log}");

    // 2. A later push: its previous head, fetched (the shallow checkout has only the commit).
    f.push(&[("a.txt", "2\n")]);
    let second = head(&f);
    f.wait_for(2, &["queued"], Duration::from_secs(10)).await;
    tokio::task::block_in_place(|| run_once(&r));
    let (status, log) = status_and_log(&f, 2).await;
    assert_eq!(status, "passed", "{log}");
    assert!(
        log.contains(&format!("base=[{first}] head=[{second}]")),
        "{log}"
    );
    assert!(log.lines().any(|l| l.trim() == "commit"), "{log}");

    // 3. A new branch: where it left the default branch.
    f.work.run(&["checkout", "-qb", "feature"]);
    std::fs::write(f.work.dir().join("b.txt"), "b\n").unwrap();
    f.work.run(&["add", "-A"]);
    f.work.run(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@lorx.test",
        "commit",
        "-qm",
        "b",
    ]);
    f.work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let third = head(&f);
    f.wait_for(3, &["queued"], Duration::from_secs(10)).await;
    tokio::task::block_in_place(|| run_once(&r));
    let (status, log) = status_and_log(&f, 3).await;
    assert_eq!(status, "passed", "{log}");
    assert!(
        log.contains(&format!("base=[{second}] head=[{third}]")),
        "{log}"
    );
}

/// HAL-2187: the planner puts jobs with nothing between them in one level; a runner with two
/// slots runs both at once, so the run takes about the longer job, not the two added up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jobs_in_one_level_run_at_the_same_time() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "one: echo one && sleep 4\ntwo: echo two && sleep 4\n",
    )]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    let log = f.server.scratch().join("slots.log");
    let mut child = r.spawn_with(&log, &["--slots", "2"]);
    let run = f.wait_for(1, &["passed"], Duration::from_secs(40)).await;
    child.kill().unwrap();
    child.wait().unwrap();
    let jobs = run["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2, "{run}");
    let at =
        |j: &Value, k: &str| chrono::DateTime::parse_from_rfc3339(j[k].as_str().unwrap()).unwrap();
    // Each started before the other finished.
    for (a, b) in [(&jobs[0], &jobs[1]), (&jobs[1], &jobs[0])] {
        assert!(
            at(a, "started_at") < at(b, "finished_at"),
            "they ran one after the other: {run}\n{}",
            std::fs::read_to_string(&log).unwrap_or_default()
        );
    }
}

/// A slot keeps its checkout and the job's `cache:` directories from one job to the next, and
/// cleans everything else, so each job starts as a fresh checkout would, plus its caches.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slot_keeps_its_caches_between_jobs_and_nothing_else() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    // The last step plants a hook in the kept checkout's `.git`: the runner's own git, on the
    // next job, must not run it.
    let ci = "build:\n  cache: [out]\n  steps:\n    - test ! -e leftover && touch leftover\n    - echo kept:$(ls out | tr '\\n' ' ')\n    - touch out/from-$(cat VERSION)\n    - printf '#!/bin/sh\\ntouch ../hook-ran\\n' > .git/hooks/post-checkout && chmod +x .git/hooks/post-checkout\n";
    // The scratch disk may be short of the default free room, which would (rightly) clear the
    // slot after each job: these runs ask for none.
    let once = |r: &Runner, extra: &[&str]| {
        let mut c = r.command();
        c.args(["run", "--once", "--disk-min-free", "0"])
            .args(extra);
        let out = c.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    f.push(&[(".lorx/actions/ci.yml", ci), ("VERSION", "first\n")]);
    f.wait_for(1, &["queued"], Duration::from_secs(10)).await;
    tokio::task::block_in_place(|| once(&r, &[]));
    f.wait_for(1, &["passed"], Duration::from_secs(10)).await;

    f.push(&[("VERSION", "second\n")]);
    f.wait_for(2, &["queued"], Duration::from_secs(10)).await;
    tokio::task::block_in_place(|| once(&r, &[]));
    // `leftover` from the first job was cleaned away (or the first step would fail), and what
    // the first job put in its cache is still there.
    let run = f
        .wait_for(2, &["passed", "failed"], Duration::from_secs(10))
        .await;
    let job = only_job(&run);
    let log = f.log(2, &job).await;
    assert_eq!(run["status"], "passed", "{run}\n{log}");
    assert!(log.contains("kept:from-first"), "{log}");
    let slots = r.home.join("data").join("jobs");
    let repo = std::fs::read_dir(&slots)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(repo.join("0").join("checkout").is_dir());
    assert!(
        !repo.join("0").join("hook-ran").exists(),
        "a hook a job left in .git ran on the runner"
    );

    // Over its disk cap, the runner clears the slot once the job in it is done, and says so.
    f.push(&[("VERSION", "third\n")]);
    f.wait_for(3, &["queued"], Duration::from_secs(10)).await;
    let said = tokio::task::block_in_place(|| once(&r, &["--disk-max", "1"]));
    f.wait_for(3, &["passed"], Duration::from_secs(10)).await;
    assert!(said.contains("Removed anna_app-"), "{said}");
    let jobs = r.home.join("data").join("jobs");
    let left = std::fs::read_dir(&jobs)
        .map(|d| d.flatten().count())
        .unwrap_or(0);
    assert_eq!(left, 0, "{said}");
}

/// Cancels run 1 once its only job's step has printed `started`, and gives the moment it did.
async fn cancel_when_started(f: &Fixture) -> Instant {
    f.wait_for(1, &["running"], Duration::from_secs(20)).await;
    let job = only_job(&f.run(1).await);
    let t = Instant::now();
    while !f.log(1, &job).await.contains("started") {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the step never started"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let res = f
        .web
        .post("/api/v1/repos/anna/app/runs/1/cancel", json!({}))
        .await;
    assert_eq!(res.status(), 200);
    Instant::now()
}

/// HAL-2181: the runner hears of a cancel over its stream at once, not at its next heartbeat
/// (every 15 s here, the default).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_reaches_the_runner_at_once_over_its_stream() {
    let f = Fixture::new().await;
    let r = f.runner("laptop").await;
    f.push(&[(".lorx/actions/ci.yml", "slow: echo started && sleep 120\n")]);
    let handle = tokio::task::spawn_blocking(move || r.once());
    let cancelled = cancel_when_started(&f).await;
    let out = handle.await.unwrap();
    let took = cancelled.elapsed();
    let stdout = String::from_utf8_lossy(&out.stdout);
    eprintln!("cancelled to runner done: {took:?}");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("slow: cancelled on the server, stopping it"),
        "{stdout}"
    );
    // The step stopped and the runner was done well inside one heartbeat interval.
    assert!(took < Duration::from_secs(2), "took {took:?}");
    let run = f.wait_for(1, &["cancelled"], Duration::from_secs(10)).await;
    assert_eq!(run["status"], "cancelled");
}

/// A server that does not offer the stream (404) costs a runner nothing: it says nothing about
/// it, and the cancel still arrives through the heartbeat.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_the_stream_a_cancel_arrives_through_the_heartbeat() {
    let f = Fixture::with(|c| {
        c.actions.runner_stream = false;
        // Heartbeats every second, so the test does not wait 15 s for one.
        c.actions.lease_secs = 4;
    })
    .await;
    let r = f.runner("laptop").await;
    f.push(&[(".lorx/actions/ci.yml", "slow: echo started && sleep 120\n")]);
    let handle = tokio::task::spawn_blocking(move || r.once());
    let cancelled = cancel_when_started(&f).await;
    let out = handle.await.unwrap();
    let took = cancelled.elapsed();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(
        stdout.contains("slow: cancelled on the server, stopping it"),
        "{stdout}"
    );
    assert!(
        !format!("{stdout}{stderr}").contains("stream"),
        "the missing stream was mentioned: {stdout}{stderr}"
    );
    assert!(took < Duration::from_secs(5), "took {took:?}");
    let run = f.wait_for(1, &["cancelled"], Duration::from_secs(10)).await;
    assert_eq!(run["status"], "cancelled");
}

/// HAL-2344, end to end: a secret set on the repository reaches the real runner's step, the
/// step uses the real value, and every log line shows it masked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_secret_reaches_the_step_and_the_log_shows_it_masked() {
    let key = tempfile::tempdir().unwrap();
    let key_file = key.path().join("secrets.key");
    std::fs::write(&key_file, hex::encode([3u8; 32])).unwrap();
    let f = Fixture::with(move |c| c.secrets.master_key_file = Some(key_file)).await;
    let value = "tok-runner-1a2b3c4d";
    let res = f
        .web
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/secrets/DEPLOY_TOKEN",
            Some(json!({ "value": value })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [DEPLOY_TOKEN]\n  run: echo \"token=$DEPLOY_TOKEN\" && printf %s \"$DEPLOY_TOKEN\" | sha256sum | cut -c1-64\n",
    )]);
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (status, log) = status_and_log(&f, 1).await;
    assert_eq!(status, "passed", "{log}");
    assert!(log.contains("token=***"), "{log}");
    assert!(!log.contains(value), "the value reached the log: {log}");
    use sha2::Digest;
    assert!(
        log.contains(&hex::encode(sha2::Sha256::digest(value.as_bytes()))),
        "the step did not have the real value: {log}"
    );
    // Nor did it reach the runner's own output.
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!printed.contains(value), "{printed}");
}

/// Prod printed `len=0` and `val=` for a 20-character secret the server had delivered.
/// The current runner must put that value in the step environment, and the log must mask it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_twenty_character_secret_reaches_the_step_environment() {
    let key = tempfile::tempdir().unwrap();
    let key_file = key.path().join("secrets.key");
    std::fs::write(&key_file, hex::encode([3u8; 32])).unwrap();
    let f = Fixture::with(move |c| c.secrets.master_key_file = Some(key_file)).await;
    let value = "fake-token-len-20!!!";
    assert_eq!(value.len(), 20);
    let res = f
        .web
        .send(
            reqwest::Method::PUT,
            "/api/v1/repos/anna/app/secrets/FAKE_TOKEN",
            Some(json!({ "value": value })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let r = f.runner("laptop").await;
    f.push(&[(
        ".lorx/actions/ci.yml",
        "deploy:\n  secrets: [FAKE_TOKEN]\n  run: echo \"len=${#FAKE_TOKEN}\" && echo \"val=$FAKE_TOKEN\"\n",
    )]);
    let out = tokio::task::spawn_blocking(move || r.once()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (status, log) = status_and_log(&f, 1).await;
    assert_eq!(status, "passed", "{log}");
    assert!(log.contains("len=20"), "{log}");
    assert!(log.contains("val=***"), "{log}");
    assert!(!log.contains("len=0"), "{log}");
    assert!(!log.contains(value), "the value reached the log: {log}");
}
