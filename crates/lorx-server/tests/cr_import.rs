//! HAL-1594: GitHub pull requests imported as change requests. The owner pushes each pull
//! request's head to refs/imported/pull/<n>/head (create only, never moved or deleted), then
//! sends the records; each becomes a change request of the same number with its state, dates
//! and conversation credited to its GitHub authors, and importing again changes nothing twice.
//! Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
    url: String,
    /// main before the pull request, the pull request's head, and the merge commit.
    base: String,
    head: String,
    merge: String,
}

fn write(work: &Git, file: &str, text: &str) {
    std::fs::write(work.dir().join(file), text).unwrap();
}

fn commit(work: &Git, msg: &str) -> String {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", msg]);
    work.run(&["rev-parse", "HEAD"])
}

/// anna/app, whose history holds a merged pull request #7 (branch deleted, as on GitHub after
/// a merge), with its head pushed to refs/imported/pull/7/head.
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
    write(&work, "a.txt", "one\ntwo\nthree\n");
    let base = commit(&work, "a");
    work.run(&["switch", "-qc", "feature"]);
    write(&work, "a.txt", "one\nTWO\nthree\n");
    write(&work, "b.txt", "b\n");
    let head = commit(&work, "shout two, add b");
    work.run(&["switch", "-q", "main"]);
    work.run(&["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    let merge = work.run(&["rev-parse", "HEAD"]);
    work.run(&["push", "-q", "origin", "main"]);
    work.run(&["push", "-q", "origin", "feature:refs/imported/pull/7/head"]);
    Fixture {
        server,
        anna,
        work,
        url,
        base,
        head,
        merge,
    }
}

fn pull(f: &Fixture) -> Value {
    json!({
        "number": 7,
        "url": "https://github.com/hallelx2/app/pull/7",
        "author": "octocat",
        "title": "Shout two",
        "body": "Louder.",
        "state": "merged",
        "base_ref": "main",
        "head_ref": "feature",
        "base_sha": f.base,
        "head_sha": f.head,
        "merge_sha": f.merge,
        "merged_by": "hallelx2",
        "created_at": "2025-01-02T10:00:00Z",
        "updated_at": "2025-01-03T12:00:00Z",
        "closed_at": "2025-01-03T12:00:00Z",
        "merged_at": "2025-01-03T12:00:00Z",
        "reviews": [
            { "url": "https://github.com/hallelx2/app/pull/7#pullrequestreview-1", "author": "hallelx2", "verdict": "approve", "body": "Good.", "created_at": "2025-01-03T11:00:00Z" }
        ],
        "comments": [
            { "url": "https://github.com/hallelx2/app/pull/7#issuecomment-1", "author": "hallelx2", "body": "Why shout?", "created_at": "2025-01-02T11:00:00Z" },
            { "url": "https://github.com/hallelx2/app/pull/7#discussion_r1", "author": "hallelx2", "body": "This line.", "created_at": "2025-01-03T10:00:00Z",
              "review_url": "https://github.com/hallelx2/app/pull/7#pullrequestreview-1", "path": "a.txt", "side": "new", "line": 2 },
            { "url": "https://github.com/hallelx2/app/pull/7#discussion_r2", "author": "octocat", "body": "Because.", "created_at": "2025-01-03T10:30:00Z",
              "in_reply_to_url": "https://github.com/hallelx2/app/pull/7#discussion_r1" }
        ]
    })
}

async fn import(web: &WebClient, items: Value) -> reqwest::Response {
    web.post(
        "/api/v1/repos/anna/app/import/change-requests",
        json!({ "provider": "github", "items": items }),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_merged_pull_request_comes_across_whole_and_again_changes_nothing() {
    let f = fixture().await;
    let res = import(&f.anna, json!([pull(&f)])).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let r: Value = res.json().await.unwrap();
    assert_eq!(
        r["items"][0],
        json!({ "number": 7, "status": "created", "comments_added": 3, "reviews_added": 1, "error": null })
    );

    let cr: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/7")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (cr["state"].as_str(), cr["title"].as_str()),
        (Some("merged"), Some("Shout two"))
    );
    assert!(cr["author"].is_null());
    assert_eq!(cr["imported"]["login"], "octocat");
    assert_eq!(cr["imported"]["profile_url"], "https://github.com/octocat");
    assert_eq!(
        cr["imported"]["from"],
        "https://github.com/hallelx2/app/pull/7"
    );
    assert_eq!(cr["merge_sha"], f.merge.as_str());
    assert_eq!(cr["created_at"], "2025-01-02T10:00:00Z");
    // Opened and merged, by who did it on GitHub, when they did.
    let tl: Vec<(String, String, String)> = cr["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["kind"].as_str().unwrap().to_owned(),
                e["imported"]["login"].as_str().unwrap_or("").to_owned(),
                e["at"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(
        tl.contains(&(
            "opened".into(),
            "octocat".into(),
            "2025-01-02T10:00:00Z".into()
        )),
        "{tl:?}"
    );
    assert!(
        tl.contains(&(
            "merged".into(),
            "hallelx2".into(),
            "2025-01-03T12:00:00Z".into()
        )),
        "{tl:?}"
    );

    // The diff reads the imported commits.
    let files: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/7/files")
        .await
        .json()
        .await
        .unwrap();
    let paths: Vec<&str> = files["files"]
        .as_array()
        .or(files["items"].as_array())
        .unwrap()
        .iter()
        .map(|x| x["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["a.txt", "b.txt"]);

    // The conversation: a general thread, and a line thread with its reply, from the review.
    let threads: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/7/comments")
        .await
        .json()
        .await
        .unwrap();
    let threads = threads["items"]
        .as_array()
        .or(threads["threads"].as_array())
        .unwrap();
    assert_eq!(threads.len(), 2, "{threads:?}");
    let line = threads
        .iter()
        .find(|t| t["comments"].as_array().unwrap().len() == 2)
        .unwrap();
    let authors: Vec<&str> = line["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["imported"]["login"].as_str().unwrap())
        .collect();
    assert_eq!(authors, ["hallelx2", "octocat"]);
    let reviews: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/7/reviews")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (
            reviews["items"][0]["verdict"].as_str(),
            reviews["items"][0]["imported"]["login"].as_str()
        ),
        (Some("approve"), Some("hallelx2"))
    );

    // Again: nothing added, nothing doubled.
    let r: Value = import(&f.anna, json!([pull(&f)]))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        r["items"][0],
        json!({ "number": 7, "status": "updated", "comments_added": 0, "reviews_added": 0, "error": null })
    );

    // A change request opened here afterwards takes the next number.
    f.work.run(&["switch", "-qc", "next"]);
    write(&f.work, "c.txt", "c\n");
    commit(&f.work, "c");
    f.work.run(&["push", "-q", "origin", "next"]);
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "next", "title": "Next" }),
        )
        .await;
    assert_eq!(res.json::<Value>().await.unwrap()["number"], 8);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_be_imported_is_refused_and_says_why() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    // Only the owner.
    let res = import(&bob, json!([pull(&f)])).await;
    assert!(
        matches!(res.status().as_u16(), 403 | 404),
        "{}",
        res.status()
    );
    // A head that was never pushed.
    let mut p = pull(&f);
    p["number"] = json!(9);
    p["url"] = json!("https://github.com/hallelx2/app/pull/9");
    p["head_sha"] = json!("1".repeat(40));
    let r: Value = import(&f.anna, json!([p])).await.json().await.unwrap();
    assert_eq!(r["items"][0]["status"], "refused");
    assert!(
        r["items"][0]["error"]
            .as_str()
            .unwrap()
            .contains("refs/imported/pull/9/head")
    );
    // A number already used by a change request made here.
    f.work.run(&["switch", "-qc", "native"]);
    write(&f.work, "n.txt", "n\n");
    commit(&f.work, "n");
    f.work.run(&["push", "-q", "origin", "native"]);
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "native", "title": "Native" }),
        )
        .await;
    let native: i64 = res.json::<Value>().await.unwrap()["number"]
        .as_i64()
        .unwrap();
    let mut p = pull(&f);
    p["number"] = json!(native);
    p["url"] = json!("https://github.com/hallelx2/app/pull/1");
    let r: Value = import(&f.anna, json!([p])).await.json().await.unwrap();
    assert_eq!(r["items"][0]["status"], "refused", "{r}");
    // Not a GitHub page.
    let mut p = pull(&f);
    p["url"] = json!("https://evil.example/pull/7");
    let r: Value = import(&f.anna, json!([p])).await.json().await.unwrap();
    assert_eq!(r["items"][0]["status"], "refused");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn imported_heads_can_be_created_by_the_owner_and_never_moved_or_deleted() {
    let f = fixture().await;
    let push = |args: &[&str]| {
        f.work
            .output(&[&["push", "-q", "origin"][..], args].concat())
    };
    // Moving it.
    assert!(!push(&["main:refs/imported/pull/7/head"]).status.success());
    // Deleting it.
    assert!(!push(&[":refs/imported/pull/7/head"]).status.success());
    // Anything but pull/<n>/head.
    assert!(!push(&["main:refs/imported/whatever"]).status.success());
    // A new one is fine.
    assert!(push(&["main:refs/imported/pull/8/head"]).status.success());
    let _ = &f.url;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owners_token_imports_as_bit_does() {
    let f = fixture().await;
    // A token with write access to code and change requests, as `bit auth login` gives.
    let res = f
        .anna
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "bit", "expires_in_days": 7, "repo_scope": "all_mine",
            "permissions": { "code": "write", "change_requests": "write" } }),
        )
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = reqwest::Client::new()
        .post(
            f.server
                .url("/api/v1/repos/anna/app/import/change-requests"),
        )
        .bearer_auth(&secret)
        .json(&json!({ "provider": "github", "items": [pull(&f)] }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let r: Value = res.json().await.unwrap();
    assert_eq!(r["items"][0]["status"], "created");
    // A token without change request access cannot.
    let res = f
        .anna
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "code", "expires_in_days": 7, "repo_scope": "all_mine",
            "permissions": { "code": "write" } }),
        )
        .await;
    let code_only = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = reqwest::Client::new()
        .post(
            f.server
                .url("/api/v1/repos/anna/app/import/change-requests"),
        )
        .bearer_auth(&code_only)
        .json(&json!({ "provider": "github", "items": [pull(&f)] }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 403);
}
