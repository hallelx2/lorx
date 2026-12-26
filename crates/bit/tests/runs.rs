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
}

#[test]
fn help_lists_the_runs_commands() {
    let machine = Machine::new();
    let dir = machine.path("work");
    let (code, out) = machine.bit_in(&dir, &["runs", "--help"]);
    assert_eq!(code, 0, "{out}");
    for word in ["list", "view", "logs", "watch", "cancel", "rerun"] {
        assert!(out.contains(word), "help missing {word}:\n{out}");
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
    let json = blocking(move || g.ok(&["runs", "list", "--json", "--status", "queued"])).await;
    assert!(json.contains("\"workflow\""), "{json}");
    assert!(json.contains("\"ci\""), "{json}");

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
    assert!(
        watched.contains("cancelled") || watched.contains("run #1"),
        "{watched}"
    );

    let g = f.clone();
    let rerun = blocking(move || g.ok(&["runs", "rerun", "1"])).await;
    assert!(
        rerun.contains("attempt 2") || rerun.contains("run #1"),
        "{rerun}"
    );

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

    let g = f.clone();
    let filtered =
        blocking(move || g.ok(&["runs", "list", "--branch", "main", "--limit", "5"])).await;
    assert!(filtered.contains("ci"), "{filtered}");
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
