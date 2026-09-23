//! HAL-1429 and HAL-1431: stock git against the server over HTTP. Clone, fetch and push
//! (new branch, fast-forward, rejected non-fast-forward, delete), protocol v0 and v2, and who
//! may do what with which token. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.
//!
//! The git client runs as a blocking process, so these tests use the multi-threaded runtime:
//! the server keeps answering on another worker.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::StatusCode;
use serde_json::{Value, json};

async fn repo(web: &WebClient, name: &str, visibility: &str, readme: bool) {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": visibility, "init_readme": readme }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
}

async fn token(web: &WebClient, scope: Value, code: &str) -> String {
    let res = web
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": scope, "permissions": { "code": code } }))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// `http://<user>:<secret>@host/owner/name.git`, or anonymous.
fn url(server: &TestServer, path: &str, secret: Option<&str>) -> String {
    let base = server.base_url();
    match secret {
        Some(s) => base.replacen("http://", &format!("http://x-token:{s}@"), 1) + path,
        None => base + path,
    }
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn commit(work: &Git, file: &str, text: &str) {
    std::fs::write(work.dir().join(file), text).unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", text]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clone_fetch_and_push_like_any_git_host() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "public", true).await;
    let write = token(&anna, json!("all_mine"), "write").await;
    let scratch = Git::new(server.scratch());

    // Anonymous clone of a public repository, over v2 and over v0.
    for (dir, version) in [("v2", "2"), ("v0", "0")] {
        let out = scratch.output(&[
            "-c",
            &format!("protocol.version={version}"),
            "clone",
            "-q",
            &url(&server, "/anna/app.git", None),
            dir,
        ]);
        assert!(
            out.status.success(),
            "clone over v{version}: {}",
            stderr(&out)
        );
    }
    let work = Git::new(server.scratch().join("v2"));
    work.run(&[
        "remote",
        "set-url",
        "origin",
        &url(&server, "/anna/app.git", Some(&write)),
    ]);

    // A new branch, then a fast-forward of main.
    work.run(&["switch", "-qc", "feature"]);
    commit(&work, "f.txt", "feature work");
    work.run(&["push", "-q", "origin", "feature"]);
    work.run(&["switch", "-q", "main"]);
    commit(&work, "a.txt", "on main");
    work.run(&["push", "-q", "origin", "main"]);

    // The other clone fetches both.
    let other = Git::new(server.scratch().join("v0"));
    other.run(&["fetch", "-q", "origin"]);
    assert_eq!(
        other.run(&["rev-parse", "origin/main"]),
        work.run(&["rev-parse", "main"])
    );
    assert_eq!(
        other.run(&["rev-parse", "origin/feature"]),
        work.run(&["rev-parse", "feature"])
    );

    // A non-fast-forward is refused.
    other.run(&[
        "remote",
        "set-url",
        "origin",
        &url(&server, "/anna/app.git", Some(&write)),
    ]);
    commit(&other, "b.txt", "diverged");
    let out = other.output(&["push", "origin", "main"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("rejected"), "{}", stderr(&out));

    // Deleting a branch.
    work.run(&["push", "-q", "origin", "--delete", "feature"]);
    let refs = work.run(&["ls-remote", "--heads", "origin"]);
    assert!(
        refs.contains("refs/heads/main") && !refs.contains("refs/heads/feature"),
        "{refs}"
    );

    // The API sees the pushed data.
    let r: Value = anna
        .get("/api/v1/repos/anna/app")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r["empty"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_empty_repository_takes_its_first_push() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "fresh", "private", false).await;
    let write = token(&anna, json!({ "repo": "anna/fresh" }), "write").await;
    let work = Git::new(server.scratch().join("fresh"));
    work.run(&["init", "-q", "-b", "main"]);
    commit(&work, "a.txt", "first");
    work.run(&[
        "push",
        "-q",
        &url(&server, "/anna/fresh.git", Some(&write)),
        "main",
    ]);
    let clone = Git::new(server.scratch());
    clone.run(&[
        "clone",
        "-q",
        &url(&server, "/anna/fresh.git", Some(&write)),
        "copy",
    ]);
    assert!(server.scratch().join("copy/a.txt").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_may_clone_and_push_what() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "secret", "private", true).await;
    repo(&anna, "other", "private", true).await;
    repo(&anna, "open", "public", true).await;
    let read = token(&anna, json!("all_mine"), "read").await;
    let write = token(&anna, json!("all_mine"), "write").await;
    let elsewhere = token(&anna, json!({ "repo": "anna/other" }), "write").await;
    let scratch = Git::new(server.scratch());
    let clone = |dir: &str, path: &str, secret: Option<&str>| {
        scratch.output(&["clone", "-q", &url(&server, path, secret), dir])
    };

    // Private: no token → asked to authenticate; a read token clones.
    let out = clone("a", "/anna/secret.git", None);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("could not read Username")
            || stderr(&out).contains("Authentication failed"),
        "{}",
        stderr(&out)
    );
    assert!(clone("b", "/anna/secret.git", Some(&read)).status.success());

    // ...but cannot push: 403.
    let work = Git::new(server.scratch().join("b"));
    commit(&work, "x.txt", "change");
    let out = work.output(&["push", "origin", "main"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("403"), "{}", stderr(&out));
    // A write token can.
    work.run(&[
        "push",
        "-q",
        &url(&server, "/anna/secret.git", Some(&write)),
        "main",
    ]);

    // A token scoped to another repository: this one does not exist for it.
    let out = clone("c", "/anna/secret.git", Some(&elsewhere));
    assert!(!out.status.success());
    assert!(stderr(&out).contains("not found"), "{}", stderr(&out));

    // Public: anonymous clone works, anonymous push is asked to authenticate.
    assert!(clone("d", "/anna/open.git", None).status.success());
    let open = Git::new(server.scratch().join("d"));
    commit(&open, "y.txt", "anon");
    let out = open.output(&["push", "origin", "main"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("could not read Username")
            || stderr(&out).contains("Authentication failed"),
        "{}",
        stderr(&out)
    );
}

async fn info_refs(server: &TestServer, path: &str, auth: Option<&str>) -> (StatusCode, String) {
    let mut req = reqwest::Client::new().get(server.url(path));
    if let Some(a) = auth {
        req = req.header("authorization", a);
    }
    let res = req.send().await.unwrap();
    let status = res.status();
    let challenge = res
        .headers()
        .get("www-authenticate")
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    (status, challenge)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_and_invisible_repositories_answer_alike() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    repo(&anna, "secret", "private", true).await;
    let tomis = token(&tomi, json!("all_mine"), "read").await;
    let q = "/info/refs?service=git-upload-pack";

    // Anonymous: a challenge either way, never a 500.
    for path in ["/anna/secret.git", "/anna/missing.git", "/ghost/any.git"] {
        assert_eq!(
            info_refs(&server, &format!("{path}{q}"), None).await,
            (StatusCode::UNAUTHORIZED, "Basic realm=\"Lorx\"".into()),
            "{path}"
        );
    }
    // With someone else's valid token: 404 either way.
    for path in ["/anna/secret.git", "/anna/missing.git"] {
        let (status, _) = info_refs(
            &server,
            &format!("{path}{q}"),
            Some(&format!("Bearer {tomis}")),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    // A bad token is challenged again, not treated as anonymous.
    let (status, _) = info_refs(
        &server,
        &format!("/anna/secret.git{q}"),
        Some("Bearer lorx_pat_nope"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // The dumb protocol is not served.
    let (status, _) = info_refs(&server, "/anna/secret.git/info/refs", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // A signed-in browser's cookies count for nothing here.
    let res = anna.get(&format!("/anna/secret.git{q}")).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoked_and_expired_tokens_stop_working_for_git_at_once() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "secret", "private", true).await;
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "read" } }))
        .await;
    let created: Value = res.json().await.unwrap();
    let secret = created["secret"].as_str().unwrap().to_owned();
    let q = "/anna/secret.git/info/refs?service=git-upload-pack";
    assert_eq!(
        info_refs(&server, q, Some(&format!("Bearer {secret}")))
            .await
            .0,
        StatusCode::OK
    );
    let id = created["token"]["id"].as_str().unwrap();
    anna.send_with(
        reqwest::Method::DELETE,
        &format!("/api/v1/user/tokens/{id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(
        info_refs(&server, q, Some(&format!("Bearer {secret}")))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_expired_token_is_refused_by_git() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "secret", "private", true).await;
    let user = server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let secret = lorx_server::auth::tokens::new_secret(lorx_server::auth::tokens::SecretKind::Pat);
    server
        .state
        .store
        .create_token(lorx_db::NewToken {
            user_id: &user.id,
            kind: lorx_core::TokenKind::Pat,
            name: "old",
            secret_hash: &lorx_server::auth::tokens::sha256_hex(&secret),
            last4: "xxxx",
            repo_scope: &lorx_core::RepoScope::AllMine,
            permissions: lorx_core::Permissions {
                code: lorx_core::Level::Write,
                ..Default::default()
            },
            ttl: chrono::Duration::seconds(-1),
            max_lifetime: chrono::Duration::days(365),
            session_id: None,
        })
        .await
        .unwrap();
    let (status, _) = info_refs(
        &server,
        "/anna/secret.git/info/refs?service=git-upload-pack",
        Some(&format!("Bearer {secret}")),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_over_the_size_limit_is_refused() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.git.max_request_bytes = 64 * 1024)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "small", "private", false).await;
    let write = token(&anna, json!("all_mine"), "write").await;
    let work = Git::new(server.scratch().join("small"));
    work.run(&["init", "-q", "-b", "main"]);
    // Incompressible, so the pack really is about 512 KB.
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let noise: Vec<u8> = (0..512 * 1024)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    std::fs::write(work.dir().join("blob.bin"), noise).unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "too big"]);
    let out = work.output(&[
        "push",
        &url(&server, "/anna/small.git", Some(&write)),
        "main",
    ]);
    assert!(!out.status.success(), "{}", stderr(&out));
    let refs = Git::new(server.scratch())
        .output(&["ls-remote", &url(&server, "/anna/small.git", Some(&write))]);
    assert!(
        String::from_utf8_lossy(&refs.stdout).trim().is_empty(),
        "nothing landed"
    );
}

// ---- the review's findings --------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_streamed_push_over_the_limit_is_cut_off() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.git.max_request_bytes = 64 * 1024)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "small", "private", false).await;
    let write = token(&anna, json!("all_mine"), "write").await;
    let work = Git::new(server.scratch().join("small"));
    work.run(&["init", "-q", "-b", "main"]);
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let noise: Vec<u8> = (0..512 * 1024)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    std::fs::write(work.dir().join("blob.bin"), noise).unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "too big"]);
    // A small post buffer makes git stream the pack in chunks, with no declared length.
    let started = std::time::Instant::now();
    let out = work.output(&[
        "-c",
        "http.postBuffer=8192",
        "push",
        &url(&server, "/anna/small.git", Some(&write)),
        "main",
    ]);
    assert!(!out.status.success(), "{}", stderr(&out));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "refused promptly"
    );
    let refs = Git::new(server.scratch())
        .output(&["ls-remote", &url(&server, "/anna/small.git", Some(&write))]);
    assert!(
        String::from_utf8_lossy(&refs.stdout).trim().is_empty(),
        "nothing landed"
    );
}

fn pkt_line(s: &str) -> Vec<u8> {
    format!("{:04x}{s}", s.len() + 4).into_bytes()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_gzip_encoded_push_cannot_inflate_past_the_limit() {
    use std::io::Write;
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.git.max_request_bytes = 64 * 1024)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "bomb", "private", false).await;
    let write = token(&anna, json!("all_mine"), "write").await;

    // 8 MB of zeros, packed without compression, then gzipped: tiny on the wire.
    let work = Git::new(server.scratch().join("bomb"));
    work.run(&["init", "-q", "-b", "main"]);
    std::fs::write(work.dir().join("zeros.bin"), vec![0u8; 8 << 20]).unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "zeros"]);
    let head = work.run(&["rev-parse", "HEAD"]);
    let pack = std::process::Command::new("git")
        .args([
            "-c",
            "pack.compression=0",
            "pack-objects",
            "--stdout",
            "--revs",
        ])
        .current_dir(work.dir())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            c.stdin
                .take()
                .unwrap()
                .write_all(format!("{head}\n").as_bytes())?;
            c.wait_with_output()
        })
        .unwrap()
        .stdout;
    assert!(pack.len() > 8 << 20, "an uncompressed pack");
    let mut body = pkt_line(&format!(
        "{} {head} refs/heads/main\0report-status\n",
        "0".repeat(40)
    ));
    body.extend_from_slice(b"0000");
    body.extend_from_slice(&pack);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(&body).unwrap();
    let gz = gz.finish().unwrap();
    assert!(gz.len() < 64 * 1024, "small on the wire: {}", gz.len());

    let res = reqwest::Client::new()
        .post(server.url("/anna/bomb.git/git-receive-pack"))
        .bearer_auth(&write)
        .header("content-type", "application/x-git-receive-pack-request")
        .header("content-encoding", "gzip")
        .body(gz)
        .send()
        .await
        .unwrap();
    let answer = res.text().await.unwrap_or_default();
    assert!(!answer.contains("unpack ok"), "{answer}");
    let refs = Git::new(server.scratch())
        .output(&["ls-remote", &url(&server, "/anna/bomb.git", Some(&write))]);
    assert!(
        String::from_utf8_lossy(&refs.stdout).trim().is_empty(),
        "nothing landed"
    );
}

/// A request body that sends `first` and then nothing, forever.
fn stalling_body(first: &'static [u8]) -> reqwest::Body {
    let stream = futures_util::StreamExt::chain(
        futures_util::stream::once(async move { Ok::<_, std::io::Error>(axum_bytes(first)) }),
        futures_util::stream::pending(),
    );
    reqwest::Body::wrap_stream(stream)
}

fn axum_bytes(b: &'static [u8]) -> Vec<u8> {
    b.to_vec()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_upload_is_cut_off_at_the_idle_timeout() {
    let server = TestServer::builder()
        .configure(|c| c.git.idle_timeout_secs = 1)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "public", true).await;
    let started = std::time::Instant::now();
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        reqwest::Client::new()
            .post(server.url("/anna/app.git/git-upload-pack"))
            .header("content-type", "application/x-git-upload-pack-request")
            .body(stalling_body(b"0014command=ls-refs\n"))
            .send(),
    )
    .await
    .expect("the server ends a stalled request instead of waiting forever");
    if let Ok(res) = res {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), res.bytes())
            .await
            .expect("and its answer ends too");
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(15));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_client_cannot_take_every_git_slot() {
    let server = TestServer::builder()
        .configure(|c| {
            c.git.max_per_client = 1;
            c.git.idle_timeout_secs = 5;
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "public", true).await;
    let write = token(&anna, json!("all_mine"), "write").await;
    // Hold one slot with a stalled upload.
    let held = {
        let url = server.url("/anna/app.git/git-upload-pack");
        let write = write.clone();
        tokio::spawn(async move {
            let r = reqwest::Client::new()
                .post(url)
                .bearer_auth(write)
                .header("content-type", "application/x-git-upload-pack-request")
                .body(stalling_body(b"0014command=ls-refs\n"))
                .send()
                .await;
            // Keep the connection open: dropping it would end the request and free its slot.
            let _open = r;
            futures_util::future::pending::<()>().await;
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let (status, _) = info_refs(
        &server,
        "/anna/app.git/info/refs?service=git-upload-pack",
        Some(&format!("Bearer {write}")),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the same client's second request waits its turn"
    );
    // Someone else is unaffected.
    let (status, _) = info_refs(
        &server,
        "/anna/app.git/info/refs?service=git-upload-pack",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    held.abort();
}
