//! HAL-1436: comments and reviews on change requests. Inline threads follow their lines across
//! revisions (moved by changes above, through renames) and are marked outdated, never lost,
//! when their lines change; replies, edits, deletes, resolving; reviews and who may give them.
//! Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

fn lines(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

/// anna's public repo; main has `f.txt` (20 lines) and `keep.txt`; `feature` changes line 8
/// of `f.txt`; change request #1 from feature to main.
async fn fixture() -> Fixture {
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
    Git::new(server.scratch()).run(&["clone", "-q", &url, "work"]);
    let work = Git::new(server.scratch().join("work"));
    write(&work, "f.txt", &lines(20));
    write(&work, "keep.txt", "unchanged\n");
    commit_push(&work, "base");
    work.run(&["switch", "-qc", "feature"]);
    let mut f = lines(20);
    f = f.replace("line 8\n", "line 8, changed\n");
    write(&work, "f.txt", &f);
    commit_push(&work, "change line 8");
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Change" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, work }
}

fn write(work: &Git, file: &str, text: &str) {
    std::fs::write(work.dir().join(file), text).unwrap();
}

fn commit_push(work: &Git, msg: &str) {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", msg]);
    work.run(&["push", "-q", "origin", "HEAD"]);
}

async fn threads(web: &WebClient) -> Value {
    let res = web.get("/api/v1/repos/anna/app/crs/1/comments").await;
    assert_eq!(res.status(), 200);
    res.json().await.unwrap()
}

async fn wait_revision(web: &WebClient, n: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let c: Value = web
            .get("/api/v1/repos/anna/app/crs/1")
            .await
            .json()
            .await
            .unwrap();
        if c["revisions"].as_array().unwrap().len() >= n {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "revision {n} never came"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

async fn comment(web: &WebClient, body: Value) -> reqwest::Response {
    web.post("/api/v1/repos/anna/app/crs/1/comments", body)
        .await
}

fn thread<'a>(list: &'a Value, body: &str) -> &'a Value {
    list["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["comments"][0]["body"] == body)
        .unwrap_or_else(|| panic!("no thread {body:?} in {list}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inline_threads_follow_their_lines_and_go_outdated_not_lost() {
    let f = fixture().await;
    // On line 8 (the changed one), on lines 15..16, and on the base side's line 8.
    for (body, anchor) in [
        ("on eight", json!({ "path": "f.txt", "line": 8 })),
        (
            "on fifteen",
            json!({ "path": "f.txt", "line": 15, "end_line": 16 }),
        ),
        (
            "on the old eight",
            json!({ "path": "f.txt", "line": 8, "side": "old" }),
        ),
        ("on keep", json!({ "path": "keep.txt", "line": 1 })),
    ] {
        let res = comment(&f.anna, json!({ "body": body, "anchor": anchor })).await;
        assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    }
    let t = threads(&f.anna).await;
    assert_eq!(
        thread(&t, "on eight")["position"],
        json!({ "path": "f.txt", "line": 8, "end_line": 8 })
    );
    assert_eq!(thread(&t, "on eight")["outdated"], false);

    // Revision 2: three lines added at the top, nothing near the comments.
    let mut text = std::fs::read_to_string(f.work.dir().join("f.txt")).unwrap();
    text = format!("new a\nnew b\nnew c\n{text}");
    write(&f.work, "f.txt", &text);
    commit_push(&f.work, "three lines on top");
    wait_revision(&f.anna, 2).await;
    let t = threads(&f.anna).await;
    assert_eq!(t["revision"], 2);
    let eight = thread(&t, "on eight");
    assert_eq!(
        eight["position"],
        json!({ "path": "f.txt", "line": 11, "end_line": 11 })
    );
    assert_eq!(eight["anchor"]["line"], 8, "where it was written stays");
    assert_eq!(eight["anchor"]["revision"], 1);
    assert_eq!(
        thread(&t, "on fifteen")["position"],
        json!({ "path": "f.txt", "line": 18, "end_line": 19 })
    );
    // The base side did not move.
    assert_eq!(
        thread(&t, "on the old eight")["position"],
        json!({ "path": "f.txt", "line": 8, "end_line": 8 })
    );

    // Revision 3: line 18 (was 15) removed: that thread is outdated, and still there.
    let text = std::fs::read_to_string(f.work.dir().join("f.txt")).unwrap();
    write(&f.work, "f.txt", &text.replace("line 15\n", ""));
    commit_push(&f.work, "remove line 15");
    wait_revision(&f.anna, 3).await;
    let t = threads(&f.anna).await;
    let fifteen = thread(&t, "on fifteen");
    assert_eq!(fifteen["outdated"], true);
    assert!(fifteen["position"].is_null());
    assert_eq!(fifteen["comments"][0]["body"], "on fifteen", "not lost");
    assert_eq!(thread(&t, "on eight")["outdated"], false);

    // Revision 4: keep.txt renamed: its thread follows the file.
    f.work.run(&["mv", "keep.txt", "kept.txt"]);
    commit_push(&f.work, "rename");
    wait_revision(&f.anna, 4).await;
    let t = threads(&f.anna).await;
    assert_eq!(
        thread(&t, "on keep")["position"],
        json!({ "path": "kept.txt", "line": 1, "end_line": 1 })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replies_edits_deletes_and_resolving() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    let carol = f.server.sign_up("carol").await;
    // bob can take part in anna's public repository's change requests.
    let res = comment(&bob, json!({ "body": "A general question" })).await;
    assert_eq!(res.status(), 201);
    let t = threads(&f.anna).await;
    let q = thread(&t, "A general question");
    assert!(q["anchor"].is_null());
    let id = q["id"].as_str().unwrap().to_owned();
    // Replies, to the thread or to one of its comments.
    let res = f
        .anna
        .post(
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}/replies"),
            json!({ "body": "An answer" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let t: Value = res.json().await.unwrap();
    let q = thread(&t, "A general question");
    let answer_id = q["comments"][1]["id"].as_str().unwrap().to_owned();
    assert_eq!(q["comments"][1]["author"], "anna");
    let res = bob
        .post(
            &format!("/api/v1/repos/anna/app/crs/1/comments/{answer_id}/replies"),
            json!({ "body": "Thanks" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let t: Value = res.json().await.unwrap();
    assert_eq!(
        thread(&t, "A general question")["comments"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // Only its author edits a comment.
    let res = f
        .anna
        .send(
            Method::PATCH,
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}"),
            Some(json!({ "body": "hijacked" })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}"),
            Some(json!({ "body": "A better question" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let t: Value = res.json().await.unwrap();
    assert!(thread(&t, "A better question")["comments"][0]["edited_at"].is_string());

    // Resolving: carol (neither the thread's nor the request's author, no write access) may
    // not; bob (the thread's author) and anna (the request's author, and the owner) may.
    let res = carol
        .post(
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}/resolve"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = bob
        .post(
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}/resolve"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200);
    let t: Value = res.json().await.unwrap();
    assert_eq!(thread(&t, "A better question")["resolved"], true);
    assert_eq!(thread(&t, "A better question")["resolved_by"], "bob");
    let res = f
        .anna
        .post(
            &format!("/api/v1/repos/anna/app/crs/1/comments/{id}/unresolve"),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200);

    // Deleting: carol may not delete bob's; anna (the repository's admin) may. Its place stays.
    let res = carol
        .send(
            Method::DELETE,
            &format!("/api/v1/repos/anna/app/crs/1/comments/{answer_id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = f
        .anna
        .send(
            Method::DELETE,
            &format!("/api/v1/repos/anna/app/crs/1/comments/{answer_id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), 204);
    let t = threads(&f.anna).await;
    let gone = &thread(&t, "A better question")["comments"][1];
    assert_eq!(
        (gone["deleted"].as_bool(), gone["body"].as_str()),
        (Some(true), Some(""))
    );

    // The timeline and the outbox saw it all.
    let c: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/1")
        .await
        .json()
        .await
        .unwrap();
    let kinds: Vec<&str> = c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    for k in [
        "commented",
        "replied",
        "resolved",
        "unresolved",
        "comment_edited",
        "comment_deleted",
    ] {
        assert!(kinds.contains(&k), "{k} in {kinds:?}");
    }
    let events = f.server.state.store.events_after(0, 1000).await.unwrap();
    let actions: Vec<String> = events
        .iter()
        .filter(|e| e.kind == "change_request_commented")
        .map(|e| {
            serde_json::from_str::<Value>(&e.payload).unwrap()["action"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    for a in ["created", "edited", "deleted", "resolved", "unresolved"] {
        assert!(actions.iter().any(|x| x == a), "{a} in {actions:?}");
    }
    // Resolving is a conversation, not a change to the request: no update event from it.
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == "change_request_updated")
            .count(),
        0,
        "nothing but comments happened"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reviews_and_who_may_give_them() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    let review = |web: &WebClient, body: Value| {
        let web = web.clone();
        async move { web.post("/api/v1/repos/anna/app/crs/1/reviews", body).await }
    };
    // Not on your own request.
    let res = review(&f.anna, json!({ "verdict": "approve" })).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    // But you may comment on it.
    assert_eq!(
        review(&f.anna, json!({ "verdict": "comment", "body": "notes" }))
            .await
            .status(),
        201
    );
    // Changes requested need a word; with inline comments that start threads.
    let res = review(&bob, json!({ "verdict": "request_changes" })).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let res = review(
        &bob,
        json!({ "verdict": "request_changes", "body": "Two things", "comments": [
            { "body": "Why this?", "anchor": { "path": "f.txt", "line": 8 } },
            { "body": "And this", "anchor": { "path": "f.txt", "line": 1, "end_line": 2 } },
        ] }),
    )
    .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let reviews: Value = res.json().await.unwrap();
    let r = reviews["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["author"] == "bob")
        .unwrap();
    assert_eq!(
        (
            r["verdict"].as_str(),
            r["revision"].as_i64(),
            r["stale"].as_bool()
        ),
        (Some("request_changes"), Some(1), Some(false))
    );
    assert_eq!(r["threads"].as_array().unwrap().len(), 2);
    let t = threads(&bob).await;
    assert_eq!(thread(&t, "Why this?")["comments"][0]["review"], r["id"]);
    // An inline comment on a line the file does not have is refused, and nothing is kept.
    let res = review(
        &bob,
        json!({ "verdict": "approve", "comments": [
        { "body": "far", "anchor": { "path": "f.txt", "line": 999 } } ] }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    // Approving; a new revision makes it stale.
    assert_eq!(
        review(&bob, json!({ "verdict": "approve" })).await.status(),
        201
    );
    write(&f.work, "more.txt", "more\n");
    commit_push(&f.work, "more");
    wait_revision(&f.anna, 2).await;
    let reviews: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/1/reviews")
        .await
        .json()
        .await
        .unwrap();
    let approve = reviews["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["verdict"] == "approve")
        .unwrap();
    assert_eq!(approve["stale"], true);
    let events = f.server.state.store.events_after(0, 1000).await.unwrap();
    assert!(events.iter().any(|e| e.kind == "change_request_reviewed"));
    // A closed request takes comments, not verdicts.
    f.anna
        .post("/api/v1/repos/anna/app/crs/1/close", json!({}))
        .await;
    let res = review(&bob, json!({ "verdict": "approve" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        review(&bob, json!({ "verdict": "comment", "body": "late" }))
            .await
            .status(),
        201
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comments_are_checked() {
    let f = fixture().await;
    for (body, why) in [
        (json!({ "body": "" }), "empty"),
        (
            json!({ "body": "x", "anchor": { "path": "nope.txt", "line": 1 } }),
            "no such file",
        ),
        (
            json!({ "body": "x", "anchor": { "path": "f.txt", "line": 21 } }),
            "past the end",
        ),
        (
            json!({ "body": "x", "anchor": { "path": "f.txt", "line": 5, "end_line": 4 } }),
            "backwards",
        ),
        (
            json!({ "body": "x", "anchor": { "path": "f.txt", "line": 1, "side": "left" } }),
            "no such side",
        ),
        (
            json!({ "body": "x", "anchor": { "path": "f.txt", "line": 1, "revision": 9 } }),
            "no such revision",
        ),
    ] {
        let res = comment(&f.anna, body).await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{why}");
    }
    // Signed out: not allowed to write, allowed to read.
    let anon = reqwest::Client::new();
    let res = anon
        .post(f.server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .json(&json!({ "body": "hi" }))
        .send()
        .await
        .unwrap();
    assert!(
        res.status() == 401 || res.status() == 403,
        "{}",
        res.status()
    );
    let res = anon
        .get(f.server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    // A token needs write access to change requests to comment.
    let res = f
        .anna
        .post("/api/v1/user/tokens", json!({ "name": "read", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "read", "change_requests": "read" } }))
        .await;
    let read_only = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = anon
        .post(f.server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .bearer_auth(&read_only)
        .json(&json!({ "body": "hi" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn old_side_comments_use_the_current_merge_base() {
    let f = fixture().await;
    // feature: the line-8 change, then keep.txt grows to 11 lines, then one more change.
    write(&f.work, "keep.txt", &format!("unchanged\n{}", lines(10)));
    f.work.run(&["add", "-A"]);
    f.work.run(&["commit", "-qm", "keep grows"]);
    let grown = f.work.run(&["rev-parse", "HEAD"]);
    write(&f.work, "later.txt", "later\n");
    commit_push(&f.work, "later");
    wait_revision(&f.anna, 2).await;
    // main takes the first two commits: the merge base moves, with no new revision.
    f.work
        .run(&["push", "-q", "origin", &format!("{grown}:refs/heads/main")]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let c: Value = f
            .anna
            .get("/api/v1/repos/anna/app/crs/1")
            .await
            .json()
            .await
            .unwrap();
        if c["merge_base"] == grown.as_str() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the base never moved: {c}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    // keep.txt has 11 lines at the current merge base (1 at the old one).
    let res = comment(
        &f.anna,
        json!({ "body": "old five", "anchor": { "path": "keep.txt", "line": 5, "side": "old" } }),
    )
    .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let t = threads(&f.anna).await;
    assert_eq!(
        thread(&t, "old five")["position"],
        json!({ "path": "keep.txt", "line": 5, "end_line": 5 })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn anchors_need_read_access_to_the_code() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let token = |perms: Value| {
        let anna = anna.clone();
        async move {
            let res = anna
                .post("/api/v1/user/tokens", json!({ "name": "t", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": perms }))
                .await;
            res.json::<Value>().await.unwrap()["secret"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let writer = token(json!({ "code": "write" })).await;
    let crs_only = token(json!({ "change_requests": "write" })).await;
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{writer}@"), 1)
        + "/anna/app.git";
    Git::new(server.scratch()).run(&["clone", "-q", &url, "work"]);
    let work = Git::new(server.scratch().join("work"));
    work.run(&["switch", "-qc", "feature"]);
    write(&work, "f.txt", &lines(5));
    commit_push(&work, "f");
    assert_eq!(
        anna.post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "t" })
        )
        .await
        .status(),
        201
    );
    let res = comment(
        &anna,
        json!({ "body": "on one", "anchor": { "path": "f.txt", "line": 1 } }),
    )
    .await;
    assert_eq!(res.status(), 201);
    let client = reqwest::Client::new();
    // A token for change requests alone: general comments yes, lines of files no.
    let res = client
        .post(server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .bearer_auth(&crs_only)
        .json(&json!({ "body": "probe", "anchor": { "path": "f.txt", "line": 99 } }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = client
        .post(server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .bearer_auth(&crs_only)
        .json(&json!({ "body": "general" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    // And its listing says where nothing is now.
    let t: Value = client
        .get(server.url("/api/v1/repos/anna/app/crs/1/comments"))
        .bearer_auth(&crs_only)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(t["positions_computed"], false);
    assert!(thread(&t, "on one")["position"].is_null());
    assert_eq!(thread(&t, "on one")["outdated"], false);
}
