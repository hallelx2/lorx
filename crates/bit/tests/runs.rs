//! `bit runs` against a real server: list, view, logs, watch, cancel and rerun, with the
//! repository taken from the checkout's remote (or `--repo`). Parsing of the command line is
//! also covered by unit tests in `src/runs.rs`.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

use lorx_testkit::{TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["home", "config", "keyring", "work"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        std::fs::write(
            dir.path().join("gitconfig"),
            "[user]\n\tname = Anna\n\temail = anna@example.com\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        Self { dir }
    }

    fn path(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }

    fn env(&self, c: &mut Command) {
        c.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LORX_TEST_KEYRING_DIR", self.path("keyring"))
            .env("LORX_NO_BROWSER", "1")
            .env("BIT_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1");
    }

    fn bit_in(&self, dir: &Path, args: &[&str]) -> (i32, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        self.env(&mut c);
        let out = c.current_dir(dir).args(args).output().unwrap();
        (out.status.code().unwrap_or(1), text(&out))
    }

    fn bit_stdout(&self, dir: &Path, args: &[&str]) -> (i32, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        self.env(&mut c);
        let out = c.current_dir(dir).args(args).output().unwrap();
        (
            out.status.code().unwrap_or(1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let mut c = Command::new("git");
        self.env(&mut c);
        let out = c.current_dir(dir).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn no_secrets(text: &str) {
    for prefix in ["lorx_at_", "lorx_rt_", "lorx_pat_"] {
        assert!(!text.contains(prefix), "a {prefix} token leaked:\n{text}");
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

struct Fixture {
    server: TestServer,
    anna: WebClient,
    machine: Machine,
    app: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
        require_git();
        let server = TestServer::start().await;
        let anna = server.sign_up("anna").await;
        let res = anna
            .post(
                "/api/v1/repos",
                json!({ "name": "app", "visibility": "public", "init_readme": true }),
            )
            .await;
        assert_eq!(res.status(), 201);
        let res = anna
            .post(
                "/api/v1/user/tokens",
                json!({ "name": "laptop", "expires_in_days": 7, "repo_scope": "all_mine",
                        "permissions": { "code": "write", "runs": "write" } }),
            )
            .await;
        let pat = res.json::<Value>().await.unwrap()["secret"]
            .as_str()
            .unwrap()
            .to_owned();
        let machine = Machine::new();
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        machine.env(&mut c);
        let mut child = c
            .args(["auth", "login", &server.base_url(), "--with-token"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{pat}\n").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out));
        let work = machine.path("work");
        machine.git(
            &work,
            &[
                "clone",
                "-q",
                &format!("{}/anna/app.git", server.base_url()),
                "app",
            ],
        );
        let app = work.join("app");
        Self {
            server,
            anna,
            machine,
            app,
        }
    }

    fn git(&self, args: &[&str]) -> String {
        self.machine.git(&self.app, args)
    }

    fn bit(&self, args: &[&str]) -> (i32, String) {
        let (code, out) = self.machine.bit_in(&self.app, args);
        no_secrets(&out);
        (code, out)
    }

    fn ok(&self, args: &[&str]) -> String {
        let (code, out) = self.bit(args);
        assert_eq!(code, 0, "bit {args:?} failed:\n{out}");
        out
    }

    fn ok_json(&self, args: &[&str]) -> Value {
        let (code, out) = self.machine.bit_stdout(&self.app, args);
        no_secrets(&out);
        assert_eq!(code, 0, "bit {args:?} failed:\n{out}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("bit {args:?} json: {e}\n{out}"))
    }

    fn fails(&self, args: &[&str]) -> String {
        let (code, out) = self.bit(args);
        assert_ne!(code, 0, "bit {args:?} succeeded:\n{out}");
        out
    }

    fn write(&self, file: &str, body: &str) {
        let p = self.app.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    fn commit_push(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["push", "-q", "origin", "HEAD:main"]);
    }

    async fn wait_run(&self, n: i64) -> Value {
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

    async fn start_run(&self) -> Value {
        let res = self
            .anna
            .post("/api/v1/repos/anna/app/runs", json!({ "ref": "main" }))
            .await;
        assert_eq!(
            res.status(),
            201,
            "{}",
            res.text().await.unwrap_or_default()
        );
        res.json().await.unwrap()
    }
}

#[test]
fn help_lists_the_runs_commands() {
    let machine = Machine::new();
    let dir = machine.path("work");
    let (code, out) = machine.bit_in(&dir, &["runs", "--help"]);
    assert_eq!(code, 0, "{out}");
    let commands = out
        .split("Commands:")
        .nth(1)
        .unwrap_or_else(|| panic!("help has no Commands listing:\n{out}"));
    for word in ["list", "view", "logs", "watch", "cancel", "rerun"] {
        assert!(
            commands
                .lines()
                .any(|line| line.split_whitespace().next() == Some(word)),
            "help listing missing {word}:\n{out}"
        );
    }
    let (code, out) = machine.bit_in(&dir, &["runs", "list", "--help"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("--status"), "{out}");
    assert!(out.contains("--branch"), "{out}");
    assert!(out.contains("--limit"), "{out}");
    assert!(out.contains("--json"), "{out}");
    assert!(out.contains("--repo"), "{out}");
    let (code, out) = machine.bit_in(&dir, &["runs", "view"]);
    assert_ne!(code, 0, "{out}");
    let (code, out) = machine.bit_in(&dir, &["runs", "nope"]);
    assert_ne!(code, 0, "{out}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_view_logs_cancel_rerun_and_watch_a_run() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || {
        g.write(".lorx/ci.yml", "lint: echo lint-ok\n");
        g.commit_push("workflow");
    })
    .await;
    let run = f.wait_run(1).await;
    assert_eq!(run["workflow"], "ci");
    let job_id = run["jobs"][0]["id"].as_str().unwrap().to_owned();

    // A line in the log, as a runner would write it, so `logs` has something to print.
    f.server
        .state
        .store
        .append_log(&job_id, &["lint-ok".into()])
        .await
        .unwrap();

    let g = f.clone();
    let listed = blocking(move || g.ok(&["runs", "list"])).await;
    assert!(listed.contains("1") || listed.contains("#1"), "{listed}");
    assert!(listed.contains("ci"), "{listed}");

    let g = f.clone();
    let queued =
        blocking(move || g.ok_json(&["runs", "list", "--json", "--status", "queued"])).await;
    let queued = queued.as_array().expect("list --json is an array");
    assert!(
        queued
            .iter()
            .any(|r| r["number"] == 1 && r["workflow"] == "ci"),
        "{queued:?}"
    );

    let g = f.clone();
    let view = blocking(move || g.ok(&["runs", "view", "1"])).await;
    assert!(view.contains("run #1"), "{view}");
    assert!(view.contains("lint"), "{view}");

    let g = f.clone();
    let view_json = blocking(move || g.ok(&["runs", "view", "1", "--json"])).await;
    assert!(view_json.contains("\"workflow\""), "{view_json}");
    assert!(view_json.contains("\"jobs\""), "{view_json}");

    let g = f.clone();
    let logs = blocking(move || g.ok(&["runs", "logs", "1"])).await;
    assert!(logs.contains("lint-ok"), "{logs}");

    let g = f.clone();
    let logs_job = blocking(move || g.ok(&["runs", "logs", "1", "--job", "lint"])).await;
    assert!(logs_job.contains("lint-ok"), "{logs_job}");

    let g = f.clone();
    let missing = blocking(move || g.fails(&["runs", "logs", "1", "--job", "nope"])).await;
    assert!(missing.contains("no job"), "{missing}");

    let g = f.clone();
    let cancelled = blocking(move || g.ok(&["runs", "cancel", "1"])).await;
    assert!(cancelled.to_lowercase().contains("cancel"), "{cancelled}");

    let g = f.clone();
    let watched = blocking(move || g.fails(&["runs", "watch", "1"])).await;
    assert!(watched.contains("cancelled"), "{watched}");
    assert!(
        !watched.to_lowercase().contains("could not"),
        "watch failed while reading logs:\n{watched}"
    );

    let g = f.clone();
    let rerun = blocking(move || g.ok(&["runs", "rerun", "1"])).await;
    assert!(rerun.contains("attempt 2"), "{rerun}");
    let after = f.wait_run(1).await;
    assert_eq!(after["attempt"], 2, "{after}");

    // Leave run 1 cancelled again so the filter checks below have mixed statuses.
    let g = f.clone();
    blocking(move || g.ok(&["runs", "cancel", "1"])).await;

    // --repo works away from the checkout.
    let g = f.clone();
    blocking(move || {
        let work = g.machine.path("work");
        let (code, out) = g.machine.bit_in(
            &work,
            &[
                "runs",
                "--repo",
                "anna/app",
                "--host",
                &g.server.base_url(),
                "list",
            ],
        );
        no_secrets(&out);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("ci"), "{out}");
    })
    .await;

    // A second run, left queued, so status/branch/limit filters have something to exclude.
    f.start_run().await;
    f.wait_run(2).await;

    let g = f.clone();
    let cancelled_only =
        blocking(move || g.ok_json(&["runs", "list", "--json", "--status", "cancelled"])).await;
    let cancelled_nums: Vec<i64> = cancelled_only
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["number"].as_i64().unwrap())
        .collect();
    assert_eq!(cancelled_nums, vec![1], "{cancelled_only}");

    let g = f.clone();
    let queued_only =
        blocking(move || g.ok_json(&["runs", "list", "--json", "--status", "queued"])).await;
    let queued_nums: Vec<i64> = queued_only
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["number"].as_i64().unwrap())
        .collect();
    assert_eq!(queued_nums, vec![2], "{queued_only}");

    let g = f.clone();
    let limited = blocking(move || g.ok_json(&["runs", "list", "--json", "--limit", "1"])).await;
    let limited = limited.as_array().unwrap();
    assert_eq!(limited.len(), 1, "{limited:?}");
    assert_eq!(limited[0]["number"], 2, "{limited:?}");

    let g = f.clone();
    let on_main =
        blocking(move || g.ok_json(&["runs", "list", "--json", "--branch", "main"])).await;
    let main_nums: Vec<i64> = on_main
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["number"].as_i64().unwrap())
        .collect();
    assert_eq!(main_nums, vec![2, 1], "{on_main}");

    let g = f.clone();
    let other_branch =
        blocking(move || g.ok_json(&["runs", "list", "--json", "--branch", "no-such"])).await;
    assert_eq!(other_branch.as_array().unwrap().len(), 0, "{other_branch}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_json_is_the_api_items() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || {
        g.write(".lorx/ci.yml", "ok: echo ok\n");
        g.commit_push("workflow");
    })
    .await;
    f.wait_run(1).await;
    let g = f.clone();
    let (code, out) = blocking(move || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        g.machine.env(&mut c);
        let output = c
            .current_dir(&g.app)
            .args(["runs", "list", "--json"])
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    })
    .await;
    assert_eq!(code, 0, "{out}");
    let items: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(items[0]["number"], 1);
    assert_eq!(items[0]["workflow"], "ci");
}
