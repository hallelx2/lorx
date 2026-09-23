//! HAL-1438: `bit auth login` against a real server, then plain `git push` with bit as git's
//! credential helper. bit runs as a separate process with its own HOME, git config and a test
//! keychain directory (debug builds only), so nothing touches the machine's real ones.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use lorx_testkit::{TestServer, WebClient, require_git};
use serde_json::{Value, json};

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl hallelx2@mbp";

/// A user's machine: home, config, git config and keychain, all under one temp directory.
struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["home/.ssh", "config", "keyring", "work"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        std::fs::write(
            dir.path().join("gitconfig"),
            "[user]\n\tname = Anna\n\temail = anna@example.com\n",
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
            .env("LORX_NO_BROWSER", "1");
    }

    fn bit(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        self.env(&mut c);
        c
    }

    fn git(&self, dir: &Path, args: &[&str]) -> std::process::Output {
        let mut c = Command::new("git");
        self.env(&mut c);
        c.current_dir(dir).args(args).output().unwrap()
    }

    /// Every byte bit wrote outside the test keychain.
    fn files_outside_keychain(&self) -> String {
        fn walk(dir: &Path, skip: &Path, out: &mut String) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.starts_with(skip) {
                    continue;
                }
                if p.is_dir() {
                    walk(&p, skip, out);
                } else if let Ok(s) = std::fs::read(&p) {
                    out.push_str(&String::from_utf8_lossy(&s));
                }
            }
        }
        let mut out = String::new();
        walk(self.dir.path(), &self.path("keyring"), &mut out);
        out
    }
}

/// Runs `bit auth login <host>`, approving the code it shows as `web`. Returns bit's output.
async fn login(machine: &Machine, server: &TestServer, web: &WebClient, extra: &[&str]) -> String {
    let mut child = machine
        .bit()
        .args(["auth", "login", &server.base_url()])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        for line in BufReader::new(stdout).lines() {
            let line = line.unwrap();
            if let Some(code) = line.strip_prefix("! First copy your one-time code: ") {
                let _ = tx.send(code.to_owned());
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    let code = tokio::task::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .expect("bit shows a code")
    })
    .await
    .unwrap();
    let res = web
        .post(&format!("/api/v1/device/{code}/approve"), json!({}))
        .await;
    assert_eq!(res.status(), 204, "{}", res.text().await.unwrap());
    let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    let stdout = reader.join().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "bit auth login failed:\n{stdout}\n{stderr}"
    );
    format!("{stdout}{stderr}")
}

fn no_secrets(text: &str) {
    for prefix in ["lorx_at_", "lorx_rt_", "lorx_pat_"] {
        assert!(!text.contains(prefix), "a {prefix} token leaked:\n{text}");
    }
}

fn server() -> lorx_testkit::Builder {
    TestServer::builder().configure(|c| c.auth.device_poll_interval_secs = 1)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn after_login_git_push_needs_no_prompt() {
    require_git();
    let server = server().start().await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;
    let machine = Machine::new();
    std::fs::write(machine.path("home/.ssh/id_ed25519.pub"), KEY).unwrap();

    let out = login(&machine, &server, &anna, &[]).await;
    assert!(out.contains("Signed in as anna on"), "{out}");
    assert!(
        out.contains("key for signing"),
        "the default public key was offered and added: {out}"
    );
    no_secrets(&out);

    let url = format!("{}/anna/app.git", server.base_url());
    let work = machine.path("work");
    let clone = machine.git(&work, &["clone", "-q", &url, "app"]);
    assert!(
        clone.status.success(),
        "{}",
        String::from_utf8_lossy(&clone.stderr)
    );
    let app = work.join("app");
    std::fs::write(app.join("x.txt"), "from anna's laptop").unwrap();
    assert!(machine.git(&app, &["add", "."]).status.success());
    assert!(machine.git(&app, &["commit", "-qm", "x"]).status.success());
    let push = machine.git(&app, &["push", "-q", "origin", "main"]);
    assert!(
        push.status.success(),
        "{}",
        String::from_utf8_lossy(&push.stderr)
    );
    no_secrets(&String::from_utf8_lossy(&push.stderr));

    // Nothing secret on disk outside the keychain: not the hosts file, not git's config.
    no_secrets(&machine.files_outside_keychain());

    let status = machine.bit().args(["auth", "status"]).output().unwrap();
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(
        status.status.success() && text.contains("signed in as anna, with this device"),
        "{text}"
    );
    no_secrets(&text);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_hosts_side_by_side() {
    require_git();
    let (one, two) = (server().start().await, server().start().await);
    let anna = one.sign_up("anna").await;
    let tomi = two.sign_up("tomi").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "a", "visibility": "private", "init_readme": true }),
    )
    .await;
    tomi.post(
        "/api/v1/repos",
        json!({ "name": "t", "visibility": "private", "init_readme": true }),
    )
    .await;
    let machine = Machine::new();
    login(&machine, &one, &anna, &["--no-signing-key"]).await;
    login(&machine, &two, &tomi, &["--no-signing-key"]).await;
    let work = machine.path("work");
    for (url, dir) in [
        (format!("{}/anna/a.git", one.base_url()), "a"),
        (format!("{}/tomi/t.git", two.base_url()), "t"),
    ] {
        let out = machine.git(&work, &["clone", "-q", &url, dir]);
        assert!(
            out.status.success(),
            "{url}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let status = String::from_utf8_lossy(
        &machine
            .bit()
            .args(["auth", "status"])
            .output()
            .unwrap()
            .stdout,
    )
    .into_owned();
    assert!(
        status.contains("signed in as anna") && status.contains("signed in as tomi"),
        "{status}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn short_lived_access_tokens_refresh_behind_the_scenes() {
    require_git();
    // Access tokens that are always about to expire: every git operation refreshes.
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.device_poll_interval_secs = 1;
            c.auth.access_token_ttl_secs = 30;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;
    let machine = Machine::new();
    login(&machine, &server, &anna, &["--no-signing-key"]).await;
    let url = format!("{}/anna/app.git", server.base_url());
    for i in 0..3 {
        let out = machine.git(&machine.path("work"), &["ls-remote", &url]);
        assert!(
            out.status.success(),
            "round {i}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pasted_token_works_and_logout_forgets_everything() {
    require_git();
    let server = server().start().await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "laptop", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let pat = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let machine = Machine::new();
    let mut child = machine
        .bit()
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
    let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success() && text.contains("Signed in as anna"),
        "{text}"
    );
    no_secrets(&text);
    let url = format!("{}/anna/app.git", server.base_url());
    assert!(
        machine
            .git(&machine.path("work"), &["ls-remote", &url])
            .status
            .success()
    );

    let out = machine
        .bit()
        .args(["auth", "logout", &server.base_url()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !machine
            .git(&machine.path("work"), &["ls-remote", &url])
            .status
            .success(),
        "git has no credential any more"
    );
    let gitconfig = std::fs::read_to_string(machine.path("gitconfig")).unwrap();
    assert!(
        !gitconfig.contains("git-credential"),
        "the helper is unregistered: {gitconfig}"
    );
    assert_eq!(
        std::fs::read_dir(machine.path("keyring")).unwrap().count(),
        0,
        "the keychain entry is gone"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn logout_signs_the_device_out_on_the_server_too() {
    let server = server().start().await;
    let anna = server.sign_up("anna").await;
    let machine = Machine::new();
    login(&machine, &server, &anna, &["--no-signing-key"]).await;
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let devices =
        |s: &[lorx_core::Session]| s.iter().filter(|s| s.name.starts_with("bit ")).count();
    assert_eq!(
        devices(&server.state.store.live_sessions(&user.id).await.unwrap()),
        1
    );
    let out = machine
        .bit()
        .args(["auth", "logout", &server.base_url()])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        devices(&server.state.store.live_sessions(&user.id).await.unwrap()),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plain_text_store_after_bit_never_receives_the_token() {
    require_git();
    let server = server().start().await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;
    let machine = Machine::new();
    login(&machine, &server, &anna, &["--no-signing-key"]).await;
    // Someone later turns on git's plain-text store for every host.
    let mut c = Command::new("git");
    machine.env(&mut c);
    assert!(
        c.args(["config", "--global", "credential.helper", "store"])
            .status()
            .unwrap()
            .success()
    );

    let url = format!("{}/anna/app.git", server.base_url());
    let out = machine.git(&machine.path("work"), &["ls-remote", &url]);
    assert!(!out.status.success(), "bit refuses rather than leak");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("another credential helper"), "{stderr}");
    let stored = std::fs::read_to_string(machine.path("home/.git-credentials")).unwrap_or_default();
    no_secrets(&stored);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_git_commands_refresh_once() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| {
            c.auth.device_poll_interval_secs = 1;
            c.auth.access_token_ttl_secs = 30;
            c.auth.refresh_reuse_grace_secs = 0;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        json!({ "name": "app", "visibility": "private", "init_readme": true }),
    )
    .await;
    let machine = std::sync::Arc::new(Machine::new());
    login(&machine, &server, &anna, &["--no-signing-key"]).await;
    let url = format!("{}/anna/app.git", server.base_url());
    // Every call refreshes (the token is always near expiry) and reuse counts as theft at once:
    // without the lock, two at a time would sign the device out.
    let mut handles = Vec::new();
    for _ in 0..4 {
        let (machine, url) = (machine.clone(), url.clone());
        handles.push(tokio::task::spawn_blocking(move || {
            machine
                .git(&machine.path("work"), &["ls-remote", &url])
                .status
                .success()
        }));
    }
    for h in handles {
        assert!(
            h.await.unwrap(),
            "every concurrent git command got a working credential"
        );
    }
    let status = machine.bit().args(["auth", "status"]).output().unwrap();
    assert!(
        status.status.success(),
        "still signed in: {}",
        String::from_utf8_lossy(&status.stdout)
    );
}
