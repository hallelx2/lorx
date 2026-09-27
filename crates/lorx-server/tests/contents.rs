//! HAL-1638: writing one file through the API. A write is a commit on the branch that git sees
//! like any other push; an edit made against an old version, a file that is already there, a
//! path git would not take and a branch rule all refuse; an empty repository gets its first
//! commit. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

async fn put(c: &WebClient, repo: &str, body: Value) -> (StatusCode, Value) {
    let res = c
        .send(
            Method::PUT,
            &format!("/api/v1/repos/anna/{repo}/contents"),
            Some(body),
        )
        .await;
    let status = res.status();
    (status, res.json().await.unwrap_or(Value::Null))
}

async fn blob(c: &WebClient, repo: &str, path: &str) -> Value {
    c.get(&format!("/api/v1/repos/anna/{repo}/blob?path={path}"))
        .await
        .json()
        .await
        .unwrap()
}

async fn repo(anna: &WebClient, name: &str, readme: bool) {
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": "public", "init_readme": readme }),
        )
        .await;
    assert_eq!(res.status(), 201);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_is_created_then_edited_as_commits_git_sees() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", true).await;

    let (s, made) = put(
        &anna,
        "app",
        json!({ "path": "docs/setup.md", "content": "# Setup\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert_eq!(made["branch"], "main");
    let b = blob(&anna, "app", "docs/setup.md").await;
    assert_eq!(b["text"], "# Setup\n");
    assert_eq!(b["sha"], made["sha"]);

    // Creating it again would overwrite it: refused.
    let (s, e) = put(
        &anna,
        "app",
        json!({ "path": "docs/setup.md", "content": "x" }),
    )
    .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("exists"))
    );

    // An edit against the version it read.
    let (s, edited) = put(
        &anna,
        "app",
        json!({ "path": "docs/setup.md", "content": "# Setup\n\nRun it.\n", "sha": made["sha"], "message": "Say how" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{edited}");
    // An edit against the old version now: stale, and nothing moves.
    let (s, e) = put(
        &anna,
        "app",
        json!({ "path": "docs/setup.md", "content": "lost update", "sha": made["sha"] }),
    )
    .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("stale"))
    );
    // The same content again: nothing to commit.
    let (s, e) = put(
        &anna,
        "app",
        json!({ "path": "docs/setup.md", "content": "# Setup\n\nRun it.\n", "sha": edited["sha"] }),
    )
    .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("unchanged"))
    );

    // git sees both commits, by anna, with their messages, as the branch's history.
    let clone = Git::new(server.scratch());
    clone.run(&[
        "clone",
        "-q",
        &format!("{}/anna/app.git", server.base_url()),
        "seen",
    ]);
    let seen = Git::new(server.scratch().join("seen"));
    assert_eq!(
        seen.run(&["rev-parse", "HEAD"]),
        edited["commit"].as_str().unwrap()
    );
    assert_eq!(
        seen.run(&["log", "--format=%an %s", "-2"]),
        "anna Say how\nanna Create docs/setup.md"
    );
    assert_eq!(
        std::fs::read_to_string(server.scratch().join("seen/docs/setup.md")).unwrap(),
        "# Setup\n\nRun it.\n"
    );
    // ...and the server recorded them as pushes, which activity and actions consume.
    let events = server.state.store.events_after(0, 1000).await.unwrap();
    assert!(events.iter().filter(|e| e.kind == "push").count() >= 2);

    // Removing it, against the version it read.
    let res = anna
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/contents",
            Some(json!({ "path": "docs/setup.md", "sha": made["sha"] })),
        )
        .await;
    assert_eq!(
        res.status(),
        StatusCode::CONFLICT,
        "a stale delete is refused"
    );
    let res = anna
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/contents",
            Some(json!({ "path": "docs/setup.md", "sha": edited["sha"] })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    let gone = anna
        .get("/api/v1/repos/anna/app/blob?path=docs/setup.md")
        .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_empty_repository_gets_its_first_commit() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "fresh", false).await;
    let (s, made) = put(
        &anna,
        "fresh",
        json!({ "path": "README.md", "content": "# fresh\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert_eq!(made["branch"], "main");
    let r: Value = anna
        .get("/api/v1/repos/anna/fresh")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r["empty"], false);
    assert_eq!(blob(&anna, "fresh", "README.md").await["text"], "# fresh\n");
    // Another branch is not born this way.
    let (s, e) = put(
        &anna,
        "fresh",
        json!({ "path": "x.md", "content": "x", "branch": "other" }),
    )
    .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("branch_missing"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn paths_git_would_not_take_are_refused() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", true).await;
    for path in ["../x", ".git/config", "a//b", "/abs", "dir/"] {
        let (s, _) = put(&anna, "app", json!({ "path": path, "content": "x" })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
    }
    // Inside a file, or onto a directory.
    let (s, _) = put(
        &anna,
        "app",
        json!({ "path": "README.md/inner", "content": "x" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = put(&anna, "app", json!({ "path": "d/f.md", "content": "x" })).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = put(&anna, "app", json!({ "path": "d", "content": "x" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Too large for the API.
    let big = "x".repeat(1024 * 1024 + 1);
    let (s, e) = put(&anna, "app", json!({ "path": "big.txt", "content": big })).await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large"))
    );
    // Bytes that are not text, as base64.
    let (s, made) = put(
        &anna,
        "app",
        json!({ "path": "logo.bin", "content": "AAEC/w==", "encoding": "base64" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert_eq!(blob(&anna, "app", "logo.bin").await["binary"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rules_and_access_apply() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let bob = server.sign_up("bob").await;
    repo(&anna, "app", true).await;

    // bob can read a public repository, not write it.
    let (s, _) = put(&bob, "app", json!({ "path": "bob.md", "content": "hi" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // A branch that changes only through change requests refuses a direct write.
    let res = anna
        .post(
            "/api/v1/repos/anna/app/rules",
            json!({ "pattern": "main", "require_change_request": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let (s, e) = put(&anna, "app", json!({ "path": "direct.md", "content": "x" })).await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("refused")),
        "{e}"
    );
    assert_eq!(
        anna.get("/api/v1/repos/anna/app/blob?path=direct.md")
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_readme_that_cannot_be_shown_is_still_named() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "bin", false).await;
    let (s, _) = put(
        &anna,
        "bin",
        json!({ "path": "README.md", "content": "AAEC/w==", "encoding": "base64" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let tree: Value = anna
        .get("/api/v1/repos/anna/bin/tree")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(tree["readme"]["path"], "README.md");
    assert_eq!(tree["readme"]["text"], Value::Null);
    assert_eq!(tree["readme"]["unshown"], "binary");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn names_git_keeps_for_itself_are_refused_and_nothing_is_written() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    // An empty repository too: a refused first write must not commit an empty tree.
    repo(&anna, "fresh", false).await;
    for path in [
        ".git\u{200c}/hooks/post-checkout",
        "GIT~1/config",
        ".git./x",
        ".git /y",
        ".gitmodules",
    ] {
        let (s, _) = put(&anna, "fresh", json!({ "path": path, "content": "x" })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{path:?}");
    }
    let r: Value = anna
        .get("/api/v1/repos/anna/fresh")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r["empty"], true, "nothing was committed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn links_are_not_turned_into_files_and_a_linked_readme_is_named() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", false).await;
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{secret}@"), 1)
        + "/anna/app.git";
    let work = Git::new(server.scratch());
    work.run(&["init", "-q", "-b", "main", "work"]);
    let work = Git::new(server.scratch().join("work"));
    std::fs::write(work.dir().join("docs.md"), "# docs\n").unwrap();
    std::os::unix::fs::symlink("docs.md", work.dir().join("README.md")).unwrap();
    work.run(&["add", "-A"]);
    work.run(&[
        "-c",
        "user.name=anna",
        "-c",
        "user.email=anna@lorx.test",
        "commit",
        "-qm",
        "link",
    ]);
    work.run(&["push", "-q", &url, "main"]);

    let tree: Value = anna
        .get("/api/v1/repos/anna/app/tree")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(tree["readme"]["path"], "README.md");
    assert_eq!(tree["readme"]["unshown"], "symlink");

    let b = blob(&anna, "app", "README.md").await;
    let (s, e) = put(
        &anna,
        "app",
        json!({ "path": "README.md", "content": "# now a file\n", "sha": b["sha"] }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
}
