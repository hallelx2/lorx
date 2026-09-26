//! HAL-1598: `bit upgrade`, against a local mirror laid out like https://git.lorx.space/dl/bit.
//! The real bit binary is copied somewhere of its own and upgraded in place.

#![cfg(unix)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
};

use sha2::{Digest, Sha256};

/// The mirror's files: published path, body.
type Files = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A minimal HTTP server over a map of paths to bodies, for as long as the test runs.
fn serve(files: Files) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let body = files
                .lock()
                .unwrap()
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, b)| b.clone());
            let resp = match body {
                Some(b) => {
                    let mut r = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    )
                    .into_bytes();
                    r.extend(b);
                    r
                }
                None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = s.write_all(&resp);
        }
    });
    format!("http://{addr}/bit")
}

fn target() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" if cfg!(target_os = "macos") => "aarch64-apple-darwin",
        "x86_64" if cfg!(target_os = "macos") => "x86_64-apple-darwin",
        "aarch64" => "aarch64-unknown-linux-musl",
        _ => "x86_64-unknown-linux-musl",
    }
}

/// A release archive holding a stand-in `bit` that prints `version`.
fn archive(version: &str) -> Vec<u8> {
    let script = format!("#!/bin/sh\necho \"bit {version}\"\n");
    let mut out = Vec::new();
    {
        let gz = flate2::write::GzEncoder::new(&mut out, flate2::Compression::fast());
        let mut t = tar::Builder::new(gz);
        let mut h = tar::Header::new_gnu();
        h.set_size(script.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        t.append_data(&mut h, "bit", script.as_bytes()).unwrap();
        t.into_inner().unwrap().finish().unwrap();
    }
    out
}

struct Mirror {
    url: String,
    files: Files,
}

impl Mirror {
    fn new() -> Mirror {
        let files = Arc::new(Mutex::new(Vec::new()));
        Mirror {
            url: serve(files.clone()),
            files,
        }
    }

    /// Publishes `version`; with `tamper`, the archive differs from its checksum.
    fn publish(&self, version: &str, tamper: bool) {
        let name = format!("bit-{version}-{}.tar.gz", target());
        let mut a = archive(version);
        let sum = hex::encode(Sha256::digest(&a));
        if tamper {
            a.push(0);
        }
        let mut f = self.files.lock().unwrap();
        f.retain(|(p, _)| !p.contains(&format!("/v{version}/")) && p != "/bit/latest");
        f.push(("/bit/latest".into(), format!("{version}\n").into_bytes()));
        f.push((format!("/bit/v{version}/{name}"), a));
        f.push((
            format!("/bit/v{version}/SHA256SUMS"),
            format!("{sum}  {name}\n").into_bytes(),
        ));
    }
}

/// The built bit, copied into a directory of its own (so upgrading it replaces the copy).
fn installed(dir: &Path) -> PathBuf {
    let bin = dir.join("bit");
    std::fs::copy(env!("CARGO_BIN_EXE_bit"), &bin).unwrap();
    bin
}

fn bit(bin: &Path, mirror: &Mirror, home: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(bin)
        .args(args)
        .env("BIT_DOWNLOAD_URL", &mirror.url)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("CARGO_HOME", home.join("cargo"))
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

const NOW: &str = env!("CARGO_PKG_VERSION");

#[test]
fn upgrade_replaces_the_binary_with_the_checked_release() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let bin = installed(&tmp.path().join("bin").tap_mkdir());
    let mirror = Mirror::new();

    // Nothing newer: nothing to do.
    mirror.publish(NOW, false);
    let (ok, out) = bit(&bin, &mirror, &home, &["upgrade"]);
    assert!(ok, "{out}");
    assert!(out.contains(&format!("bit {NOW} is the latest")), "{out}");
    let (_, out) = bit(&bin, &mirror, &home, &["upgrade", "--check"]);
    assert!(out.contains("is the latest"), "{out}");

    // A newer one whose archive does not match its checksum: refused, and bit is untouched.
    mirror.publish("99.0.0", true);
    let (_, out) = bit(&bin, &mirror, &home, &["upgrade", "--check"]);
    assert!(
        out.contains(&format!("bit 99.0.0 is out (you have {NOW})")),
        "{out}"
    );
    let (ok, out) = bit(&bin, &mirror, &home, &["upgrade"]);
    assert!(!ok, "{out}");
    assert!(out.contains("does not match its checksum"), "{out}");
    let (_, v) = bit(&bin, &mirror, &home, &["--version"]);
    assert!(v.contains(NOW), "still the old bit: {v}");

    // The real thing: bit is replaced in place.
    mirror.publish("99.0.0", false);
    let (ok, out) = bit(&bin, &mirror, &home, &["upgrade"]);
    assert!(ok, "{out}");
    assert!(
        out.contains(&format!("Upgraded bit {NOW} to 99.0.0")),
        "{out}"
    );
    let v = Command::new(&bin).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&v.stdout).trim(), "bit 99.0.0");
    // Nothing is left beside it.
    let left: Vec<_> = std::fs::read_dir(bin.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["bit"]);
}

#[test]
fn a_version_that_does_not_exist_or_a_cargo_install_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let mirror = Mirror::new();
    mirror.publish("99.0.0", false);

    let bin = installed(&tmp.path().join("bin").tap_mkdir());
    let (ok, out) = bit(&bin, &mirror, &home, &["upgrade", "--version", "98.0.0"]);
    assert!(!ok);
    assert!(out.contains("404"), "{out}");

    // Installed with cargo: cargo does its upgrades.
    let cargo_bin = home.join("cargo").join("bin").tap_mkdir();
    let bin = installed(&cargo_bin);
    let (ok, out) = bit(&bin, &mirror, &home, &["upgrade"]);
    assert!(!ok);
    assert!(out.contains("installed with cargo"), "{out}");
    let (_, v) = bit(&bin, &mirror, &home, &["--version"]);
    assert!(v.contains(NOW), "{v}");
}

trait Mkdir {
    fn tap_mkdir(self) -> Self;
}

impl Mkdir for PathBuf {
    fn tap_mkdir(self) -> Self {
        std::fs::create_dir_all(&self).unwrap();
        self
    }
}
