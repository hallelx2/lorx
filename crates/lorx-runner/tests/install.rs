//! `lorx-runner install` and `unregister`: register against a stand-in of the register API,
//! attach machine labels, write a service file, then clean the local registration up.

use std::{
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};

const RUNNER: &str = env!("CARGO_BIN_EXE_lorx-runner");

struct Machine {
    home: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn config(&self) -> PathBuf {
        self.home.path().join("runner.json")
    }

    fn command(&self) -> Command {
        let mut c = Command::new(RUNNER);
        let h = self.home.path();
        c.env("HOME", h)
            .env("XDG_CONFIG_HOME", h.join("config"))
            .env("LORX_RUNNER_CONFIG", self.config())
            .env("LORX_RUNNER_DATA", h.join("data"))
            .env("LORX_RUNNER_SERVICE_SKIP_START", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
}

fn find_headers_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|l| {
            l.split_once(':').and_then(|(k, v)| {
                k.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse().ok())
                    .flatten()
            })
        })
        .unwrap_or(0)
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn service_file(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/LaunchAgents/space.lorx.runner.plist")
    } else {
        home.join("config/systemd/user/lorx-runner.service")
    }
}

/// A one-shot stand-in for `POST /api/v1/runner/register` that echoes the labels it was sent.
struct FakeHost {
    url: String,
    last: Arc<Mutex<Value>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl FakeHost {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let last = Arc::new(Mutex::new(Value::Null));
        let flag = stop.clone();
        let captured = last.clone();
        let thread = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 4096];
                        loop {
                            match stream.read(&mut tmp) {
                                Ok(0) => break,
                                Ok(n) => {
                                    buf.extend_from_slice(&tmp[..n]);
                                    if let Some(i) = find_headers_end(&buf) {
                                        let headers = String::from_utf8_lossy(&buf[..i]);
                                        let want = content_length(&headers);
                                        if buf.len() >= i + 4 + want {
                                            break;
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        let req = String::from_utf8_lossy(&buf);
                        let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
                        let parsed: Value = serde_json::from_str(body).unwrap_or(json!({}));
                        *captured.lock().expect("never poisoned") = parsed.clone();
                        let labels = parsed["labels"].clone();
                        let name = parsed["name"].as_str().unwrap_or("runner");
                        let payload = json!({
                            "id": "rnr_test",
                            "credential": "lorx_rc_test",
                            "runner": { "name": name, "labels": labels },
                        });
                        let body = payload.to_string();
                        let resp = format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://{addr}"),
            last,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(self.url.trim_start_matches("http://"));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[test]
fn install_registers_with_machine_labels_and_unregister_cleans_up() {
    let host = FakeHost::start();
    let m = Machine::new();

    let out = m.run(&[
        "install",
        "--token",
        "lorx_rr_test",
        "--server",
        &host.url,
        "--name",
        "box-1",
        "--labels",
        "e2e",
    ]);
    assert!(
        out.status.success(),
        "install: {}\n{}",
        stdout(&out),
        stderr(&out)
    );
    let text = stdout(&out);
    assert!(text.contains("Registered box-1"), "{text}");
    assert!(text.contains("cpu-"), "auto cpu label missing: {text}");
    assert!(m.config().is_file(), "runner.json missing");

    let saved: Value = serde_json::from_str(&std::fs::read_to_string(m.config()).unwrap()).unwrap();
    let labels: Vec<String> = saved["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_owned())
        .collect();
    assert!(labels.iter().any(|l| l == "e2e"), "{labels:?}");
    assert!(
        labels.iter().any(|l| l.starts_with("cpu-")),
        "cpu label not stored: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "linux" || l == "macos"),
        "os label missing: {labels:?}"
    );

    let posted = host.last.lock().expect("never poisoned").clone();
    let posted_labels: Vec<String> = posted["labels"]
        .as_array()
        .unwrap_or_else(|| panic!("register POST had no labels: {posted}"))
        .iter()
        .map(|l| l.as_str().unwrap().to_owned())
        .collect();
    assert!(
        posted_labels.iter().any(|l| l == "e2e"),
        "custom label not sent: {posted_labels:?}"
    );
    assert!(
        posted_labels.iter().any(|l| l.starts_with("cpu-")),
        "cpu label not sent: {posted_labels:?}"
    );
    assert!(
        posted_labels.iter().any(|l| l == "linux" || l == "macos"),
        "os label not sent: {posted_labels:?}"
    );

    let status = m.run(&["status"]);
    assert!(status.status.success(), "{}", stderr(&status));
    assert!(stdout(&status).contains("box-1"));

    let gone = m.run(&["unregister"]);
    assert!(
        gone.status.success(),
        "unregister: {}\n{}",
        stdout(&gone),
        stderr(&gone)
    );
    assert!(!m.config().exists(), "runner.json still there");
    assert!(stdout(&gone).contains("Removed the local registration"));

    let again = m.run(&["unregister"]);
    assert!(again.status.success(), "{}", stderr(&again));
    assert!(stdout(&again).contains("was not registered"));
}

#[test]
fn install_with_service_writes_the_unit_and_unregister_removes_it() {
    let host = FakeHost::start();
    let m = Machine::new();

    let out = m.run(&[
        "install",
        "--token",
        "lorx_rr_test",
        "--server",
        &host.url,
        "--name",
        "svc-1",
        "--service",
    ]);
    assert!(
        out.status.success(),
        "install --service: {}\n{}",
        stdout(&out),
        stderr(&out)
    );
    let unit = service_file(m.home.path());
    assert!(unit.is_file(), "service file missing at {}", unit.display());
    let body = std::fs::read_to_string(&unit).unwrap();
    if cfg!(target_os = "macos") {
        assert!(body.contains("space.lorx.runner"), "{body}");
        assert!(body.contains("SuccessfulExit"), "{body}");
    } else {
        assert!(body.contains("Restart=on-failure"), "{body}");
        assert!(body.contains("lorx-runner"), "{body}");
        assert!(body.contains(" run"), "{body}");
    }
    assert!(
        body.contains("LORX_RUNNER_CONFIG"),
        "service file should keep the config path used at install: {body}"
    );

    let gone = m.run(&["uninstall"]);
    assert!(
        gone.status.success(),
        "uninstall: {}\n{}",
        stdout(&gone),
        stderr(&gone)
    );
    assert!(!unit.exists(), "service file still there");
    assert!(!m.config().exists(), "runner.json still there");
}

#[test]
fn unregister_without_a_registration_reports_status() {
    let m = Machine::new();
    let out = m.run(&["unregister"]);
    assert!(
        out.status.success(),
        "unregister: {}\n{}",
        stdout(&out),
        stderr(&out)
    );
    let text = stdout(&out);
    assert!(text.contains("No runner service was installed."), "{text}");
    assert!(text.contains("was not registered"), "{text}");
}

#[test]
fn install_rejects_non_loopback_http() {
    let m = Machine::new();
    let out = m.run(&[
        "install",
        "--token",
        "lorx_rr_test",
        "--server",
        "http://example.com",
    ]);
    assert!(!out.status.success(), "plain http should be refused");
    let err = stderr(&out);
    assert!(err.contains("plain http"), "{err}");
    assert!(!m.config().exists(), "runner.json should not be written");
}

#[test]
fn install_service_can_be_retried_without_a_new_token() {
    let host = FakeHost::start();
    let m = Machine::new();
    let first = m.run(&[
        "install",
        "--token",
        "lorx_rr_test",
        "--server",
        &host.url,
        "--name",
        "retry-1",
    ]);
    assert!(
        first.status.success(),
        "install: {}\n{}",
        stdout(&first),
        stderr(&first)
    );
    let retry = m.run(&["install", "--service"]);
    assert!(
        retry.status.success(),
        "install --service: {}\n{}",
        stdout(&retry),
        stderr(&retry)
    );
    assert!(stdout(&retry).contains("Using the existing registration."));
    assert!(service_file(m.home.path()).is_file());
}

#[test]
fn install_help_lists_service_and_server() {
    let out = Command::new(RUNNER)
        .args(["install", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("--token"), "{text}");
    assert!(text.contains("--server"), "{text}");
    assert!(text.contains("--service"), "{text}");
}
