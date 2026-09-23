//! HAL-1429: a 100 MB push goes through without the server holding it in memory. Alone in its
//! own test binary, so the process's peak memory reflects this push and nothing else.

use lorx_testkit::{Git, TestServer, require_git};
use serde_json::{Value, json};

/// The process's peak resident memory so far, in bytes (Linux).
fn peak_rss() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hundred_megabyte_push_streams_through() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "big", "visibility": "private" }),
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

    let work = Git::new(server.scratch().join("big"));
    work.run(&["init", "-q", "-b", "main"]);
    // Random bytes do not compress, so the pack is as large as the file.
    let mut data = vec![0u8; 100 << 20];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for chunk in data.chunks_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        chunk.copy_from_slice(&x.to_le_bytes()[..chunk.len()]);
    }
    std::fs::write(work.dir().join("blob.bin"), &data).unwrap();
    drop(data);
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "big"]);

    let before = peak_rss();
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + "/anna/big.git";
    work.run(&["-c", "http.postBuffer=1048576", "push", "-q", &url, "main"]);
    let after = peak_rss();
    if let (Some(b), Some(a)) = (before, after) {
        assert!(
            a.saturating_sub(b) < 48 << 20,
            "peak memory grew by {} MB during a 100 MB push",
            (a - b) >> 20
        );
    }
    let r: Value = anna
        .get("/api/v1/repos/anna/big")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r["empty"], false);
}
