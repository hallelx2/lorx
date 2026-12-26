//! `bit runner` subcommands: help, missing flags, bad values, and status when this machine is
//! not registered. Registration against a server is covered with the runner itself.

#![cfg(unix)]

use std::process::Command;

struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Machine {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        Machine { dir }
    }

    fn bit(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_bit"))
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.dir.path().join("home"))
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("XDG_DATA_HOME", self.dir.path().join("data"))
            .env("LORX_RUNNER_CONFIG", self.dir.path().join("runner.json"))
            .env("LORX_RUNNER_DATA", self.dir.path().join("data"))
            .env("BIT_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

#[test]
fn runner_help_lists_register_run_and_status() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&["runner", "--help"]);
    assert_eq!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("register"), "{text}");
    assert!(text.contains("run"), "{text}");
    assert!(text.contains("status"), "{text}");
}

#[test]
fn runner_register_help_and_missing_token() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&["runner", "register", "--help"]);
    assert_eq!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("--token"), "{text}");
    assert!(text.contains("--name"), "{text}");
    assert!(text.contains("--labels"), "{text}");

    let (code, out, err) = m.bit(&["runner", "register"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("--token") || text.contains("required"),
        "{text}"
    );
}

#[test]
fn runner_register_with_an_unreachable_host_fails_cleanly() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&[
        "runner",
        "register",
        "http://127.0.0.1:1",
        "--token",
        "lorx_rr_not_a_real_token",
        "--name",
        "test-runner",
        "--labels",
        "linux,gpu",
    ]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("could not reach") || text.contains("error"),
        "{text}"
    );
}

#[test]
fn runner_run_help_and_bad_flags() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&["runner", "run", "--help"]);
    assert_eq!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("--once"), "{text}");
    assert!(text.contains("--idle-exit"), "{text}");
    assert!(text.contains("--slots"), "{text}");

    let (code, out, err) = m.bit(&["runner", "run", "--idle-exit", "forever"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("idle-exit") || text.contains("15m") || text.contains("expected"),
        "{text}"
    );

    let (code, out, err) = m.bit(&["runner", "run", "--disk-max", "lots"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("lots") && (text.contains("expected a size") || text.contains("disk-max")),
        "malformed --disk-max must be rejected as a size, not as an unregistered runner: {text}"
    );
}

#[test]
fn runner_run_and_status_when_not_registered() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&["runner", "status"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("isn't registered") || text.contains("register"),
        "{text}"
    );

    let (code, out, err) = m.bit(&["runner", "run", "--once"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("isn't registered") || text.contains("register"),
        "{text}"
    );
}

#[test]
fn runner_status_help_and_unknown_subcommand() {
    let m = Machine::new();
    let (code, out, err) = m.bit(&["runner", "status", "--help"]);
    assert_eq!(code, 0, "{out}{err}");

    let (code, out, err) = m.bit(&["runner", "nope"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("unrecognized") || text.contains("unexpected") || text.contains("nope"),
        "{text}"
    );
}

#[test]
fn runner_status_reads_a_config_file() {
    let m = Machine::new();
    std::fs::write(
        m.dir.path().join("runner.json"),
        r#"{
  "host": "https://git.example.test",
  "id": "r_123",
  "credential": "secret",
  "name": "lab",
  "labels": ["linux", "x64"]
}
"#,
    )
    .unwrap();
    let (code, out, err) = m.bit(&["runner", "status"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("lab"), "{out}");
    assert!(out.contains("r_123"), "{out}");
    assert!(out.contains("https://git.example.test"), "{out}");
    assert!(out.contains("linux"), "{out}");
    assert!(
        !out.contains("secret"),
        "credential stays out of status: {out}"
    );
}
