//! HAL-1536: a server that dies leaves no git behind.
//!
//! The server runs in a child process: this same test binary, re-run with only a helper test
//! selected. The helper starts git, reports and waits to be killed. The test kills it with
//! SIGKILL (no shutdown, no drop, nothing of the server's own clean-up runs) and then looks for
//! any process still carrying that server as its owner.
//!
//! Two cases. A clone mid-request, end to end. And a git that cannot notice on its own that its
//! server is gone (an alias running `sleep`, so no pipe closes on it): the kernel's parent-death
//! signal must kill git itself, and the sweep a later server runs must kill what git started.
#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use lorx_testkit::{TestServer, require_git};
use serde_json::json;

const HELPER: &str = "helper_serves_a_stalled_clone_until_killed";
const HANG_HELPER: &str = "helper_runs_a_hanging_git_until_killed";
const HELPER_ENV: &str = "LORX_TEST_ORPHAN_HELPER";

/// Processes whose `LORX_GIT_OWNER` names `owner` (any start time).
fn owned_by(owner: u32) -> Vec<(u32, String)> {
    let prefix = format!("{}={owner}:", lorx_server::reaper::ENV_OWNER);
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(env) = std::fs::read(format!("/proc/{pid}/environ")) else {
            continue;
        };
        if env
            .split(|b| *b == 0)
            .any(|kv| kv.starts_with(prefix.as_bytes()))
        {
            let cmd = std::fs::read(format!("/proc/{pid}/cmdline"))
                .map(|c| String::from_utf8_lossy(&c).replace('\0', " "))
                .unwrap_or_default();
            // A zombie waiting for its parent to reap it is already dead.
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let zombie = stat
                .rfind(')')
                .and_then(|i| stat[i + 1..].split_whitespace().next())
                == Some("Z");
            if !zombie {
                found.push((pid, cmd));
            }
        }
    }
    found
}

/// A request body that sends `first` and then nothing, forever.
fn stalling_body(first: &'static [u8]) -> reqwest::Body {
    let stream = futures_util::StreamExt::chain(
        futures_util::stream::once(async move { Ok::<_, std::io::Error>(first.to_vec()) }),
        futures_util::stream::pending(),
    );
    reqwest::Body::wrap_stream(stream)
}

/// Not a test on its own: the server process for the test below.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "run by a_server_killed_mid_request_leaves_no_git_behind"]
async fn helper_serves_a_stalled_clone_until_killed() {
    let Some(report) = std::env::var_os(HELPER_ENV) else {
        return;
    };
    let server = TestServer::builder()
        // Long enough that only the kill can end the request.
        .configure(|c| c.git.idle_timeout_secs = 600)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "public", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let url = server.url("/anna/app.git/git-upload-pack");
    tokio::spawn(async move {
        // The answer is held open: a client that goes away has its git stopped by the server,
        // which is not what this test is about.
        let res = reqwest::Client::new()
            .post(url)
            .header("content-type", "application/x-git-upload-pack-request")
            .header("git-protocol", "version=2")
            .body(stalling_body(b"0014command=ls-refs\n"))
            .send()
            .await;
        if let Ok(r) = res {
            let _ = r.bytes().await;
        }
    });
    let me = std::process::id();
    let deadline = Instant::now() + Duration::from_secs(20);
    while owned_by(me).is_empty() {
        assert!(
            Instant::now() < deadline,
            "git never started for the stalled clone"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    std::fs::write(&report, me.to_string()).unwrap();
    // Held open until the test kills this process.
    std::future::pending::<()>().await;
}

/// Runs `helper` in a child process and waits for the pid it reports.
fn start_helper(helper_name: &str) -> (std::process::Child, u32, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("pid");
    let mut helper = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", helper_name, "--ignored", "--nocapture"])
        .env(HELPER_ENV, &report)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let server_pid = loop {
        if let Ok(s) = std::fs::read_to_string(&report)
            && let Ok(pid) = s.trim().parse::<u32>()
        {
            break pid;
        }
        if let Some(status) = helper.try_wait().unwrap() {
            panic!("the server process exited before git started: {status}");
        }
        assert!(
            Instant::now() < deadline,
            "the server process never reported"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    (helper, server_pid, dir)
}

fn gone_within(pid: u32, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat
            .rfind(')')
            .and_then(|i| stat[i + 1..].split_whitespace().next().map(str::to_owned));
        if state.is_none() || state.as_deref() == Some("Z") {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_server_killed_mid_request_leaves_no_git_behind() {
    require_git();
    let (mut helper, server_pid, _dir) = start_helper(HELPER);
    let before = owned_by(server_pid);
    assert!(!before.is_empty(), "git runs for the stalled clone");

    helper.kill().unwrap(); // SIGKILL
    helper.wait().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let left = owned_by(server_pid);
        if left.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "git outlived its server (was {before:?}): {left:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Not a test on its own: the server process for the test below. Starts, through the server's
/// own `git::command`, a git whose alias runs `sleep`: nothing it reads or writes ever closes.
#[tokio::test]
#[ignore = "run by a_git_that_cannot_notice_is_killed_and_what_it_started_is_swept"]
async fn helper_runs_a_hanging_git_until_killed() {
    let Some(report) = std::env::var_os(HELPER_ENV) else {
        return;
    };
    let mut git = lorx_server::git::command(None);
    git.args(["-c", "alias.hang=!sleep 600", "hang"]);
    let child = git.spawn().expect("start git");
    let git_pid = child.id().expect("git pid");
    let me = std::process::id();
    let deadline = Instant::now() + Duration::from_secs(10);
    // git, and the shell or sleep it started.
    while owned_by(me).len() < 2 {
        assert!(Instant::now() < deadline, "git never started its alias");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    std::fs::write(&report, git_pid.to_string()).unwrap();
    let _held = child;
    std::future::pending::<()>().await;
}

#[test]
fn a_git_that_cannot_notice_is_killed_and_what_it_started_is_swept() {
    require_git();
    let (mut helper, git_pid, _dir) = start_helper(HANG_HELPER);
    let server_pid = helper.id();
    assert!(owned_by(server_pid).len() >= 2, "git and its alias run");

    helper.kill().unwrap(); // SIGKILL
    helper.wait().unwrap();

    // The parent-death signal: git itself goes with its server.
    assert!(
        gone_within(git_pid, Duration::from_secs(2)),
        "git outlived its server: {:?}",
        owned_by(server_pid)
    );
    // What git started does not get that signal. The sweep finds it by its owner.
    lorx_server::reaper::sweep();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let left = owned_by(server_pid);
        if left.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the sweep left what a dead server's git started: {left:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
