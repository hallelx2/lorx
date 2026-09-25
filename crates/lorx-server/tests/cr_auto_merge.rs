//! HAL-1499: auto-merge happens on the server. Armed, a change request merges itself as the one
//! who armed it once it is ready and merges cleanly, with no client looking; what can clear up
//! (conflicts, a draft) waits, what cannot disarms it with the reason. Runs on SQLite, and on
//! Postgres when LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

fn write(work: &Git, file: &str, text: &str) {
    std::fs::write(work.dir().join(file), text).unwrap();
}

fn commit(work: &Git, msg: &str) -> String {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", msg]);
    work.run(&["rev-parse", "HEAD"])
}

/// main has a.txt; `feature` adds b.txt; main moves on with m.txt. Change request #1 from
/// feature to main, opened as a draft when `draft`.
async fn fixture(draft: bool) -> Fixture {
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
    write(&work, "a.txt", "a\n");
    commit(&work, "a");
    work.run(&["push", "-q", "origin", "main"]);
    work.run(&["switch", "-qc", "feature"]);
    write(&work, "b.txt", "b\n");
    commit(&work, "add b");
    work.run(&["push", "-q", "origin", "feature"]);
    work.run(&["switch", "-q", "main"]);
    write(&work, "m.txt", "m\n");
    commit(&work, "main moves on");
    work.run(&["push", "-q", "origin", "main"]);
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Add b", "draft": draft }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, work }
}

async fn cr(web: &WebClient) -> Value {
    web.get("/api/v1/repos/anna/app/crs/1")
        .await
        .json()
        .await
        .unwrap()
}

/// Waits for the request to satisfy `done`, as a client that is not there would not.
async fn until(web: &WebClient, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let c = cr(web).await;
        if done(&c) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never {what}: {}", cr(web).await);
}

async fn arm(web: &WebClient, body: Value) -> reqwest::Response {
    web.send(
        Method::PUT,
        "/api/v1/repos/anna/app/crs/1/auto-merge",
        Some(body),
    )
    .await
}

fn kinds(c: &Value) -> Vec<String> {
    c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn armed_on_a_request_that_merges_cleanly_it_merges_at_once() {
    let f = fixture(false).await;
    // Mergeability worked out first.
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    let res = arm(
        &f.anna,
        json!({ "method": "squash", "delete_branch": true, "commit_title": "Squashed b" }),
    )
    .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["state"], "merged", "{c}");
    assert_eq!(c["merged_by"], "anna");
    assert!(c["auto_merge"].is_null());
    let k = kinds(&c);
    assert!(k.contains(&"auto_merge_enabled".to_owned()), "{k:?}");
    f.work.run(&["fetch", "-q", "--prune", "origin"]);
    assert_eq!(
        f.work.run(&["log", "-1", "--format=%s", "origin/main"]),
        "Squashed b"
    );
    assert!(!f.work.run(&["branch", "-r"]).contains("origin/feature"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_draft_waits_and_merges_when_marked_ready() {
    let f = fixture(true).await;
    let res = arm(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["state"], "draft");
    assert_eq!(
        (
            c["auto_merge"]["method"].as_str(),
            c["auto_merge"]["enabled_by"].as_str()
        ),
        (Some("merge"), Some("anna"))
    );
    // Clean, but a draft: it waits.
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(cr(&f.anna).await["state"], "draft");
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "draft": false })),
        )
        .await;
    until(&f.anna, "merged", |c| c["state"] == "merged").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conflicts_wait_and_a_push_that_resolves_them_merges_it() {
    let f = fixture(false).await;
    // main changes b.txt too: a conflict.
    write(&f.work, "b.txt", "main's b\n");
    commit(&f.work, "main's b");
    f.work.run(&["push", "-q", "origin", "main"]);
    until(&f.anna, "found conflicting", |c| {
        c["mergeable"]["state"] == "conflicts"
    })
    .await;
    let res = arm(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.json::<Value>().await.unwrap()["state"], "open");
    // The author resolves it with a push; nobody is looking at the request.
    f.work.run(&["switch", "-q", "feature"]);
    f.work
        .run(&["merge", "-q", "-X", "theirs", "--no-edit", "main"]);
    f.work.run(&["push", "-q", "origin", "feature"]);
    let c = until(&f.anna, "merged", |c| c["state"] == "merged").await;
    assert_eq!(c["merged_by"], "anna");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_can_never_merge_disarms_with_the_reason() {
    let f = fixture(false).await;
    // A merge commit on the head: it can merge, but never by rebase.
    f.work.run(&["switch", "-q", "feature"]);
    f.work.run(&["merge", "-q", "--no-edit", "main"]);
    f.work.run(&["push", "-q", "origin", "feature"]);
    until(&f.anna, "checked", |c| {
        c["mergeable"]["state"] == "clean"
            && c["revisions"].as_array().is_some_and(|r| r.len() == 2)
    })
    .await;
    let res = arm(&f.anna, json!({ "method": "rebase" })).await;
    assert_eq!(res.status(), 200);
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["state"], "open");
    assert!(c["auto_merge"].is_null(), "{c}");
    let disabled = c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "auto_merge_disabled")
        .unwrap();
    assert!(disabled["actor"].is_null());
    assert!(
        disabled["data"]["reason"]
            .as_str()
            .unwrap()
            .contains("merge commits"),
        "{disabled}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelled_or_closed_it_does_not_merge() {
    let f = fixture(true).await;
    let bob = f.server.sign_up("bob").await;
    // Someone without write access can neither arm nor cancel it.
    assert_eq!(
        arm(&bob, json!({ "method": "merge" })).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        arm(&f.anna, json!({ "method": "octopus" })).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    arm(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(
        bob.send(
            Method::DELETE,
            "/api/v1/repos/anna/app/crs/1/auto-merge",
            None
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let res = f
        .anna
        .send(
            Method::DELETE,
            "/api/v1/repos/anna/app/crs/1/auto-merge",
            None,
        )
        .await;
    assert_eq!(res.status(), 200);
    let c: Value = res.json().await.unwrap();
    assert!(c["auto_merge"].is_null());
    // Ready and clean now, but cancelled: it stays open.
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "draft": false })),
        )
        .await;
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(cr(&f.anna).await["state"], "open");
    // Armed and then closed: disarmed, saying why.
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "draft": true })),
        )
        .await;
    arm(&f.anna, json!({ "method": "merge" })).await;
    f.anna
        .post("/api/v1/repos/anna/app/crs/1/close", json!({}))
        .await;
    let c = cr(&f.anna).await;
    assert!(c["auto_merge"].is_null());
    let reasons: Vec<&str> = c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "auto_merge_disabled")
        .map(|e| e["data"]["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, ["cancelled", "closed"]);
    // Closed, it cannot be armed.
    assert_eq!(
        arm(&f.anna, json!({ "method": "merge" })).await.status(),
        StatusCode::CONFLICT
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarted_server_merges_what_became_ready_while_it_was_down() {
    let f = fixture(true).await;
    arm(&f.anna, json!({ "method": "merge" })).await;
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    // Ready, as far as the database knows, with nothing having looked at it since (a server
    // that stopped between the two).
    let store = &f.server.state.store;
    let repo = store.repo_by_slug("anna", "app").await.unwrap().unwrap();
    let c = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    let anna_id = c.author_id.clone().unwrap();
    store
        .edit_change_request(
            &c.id,
            &anna_id,
            lorx_db::CrEdit {
                title: None,
                body: None,
                draft: Some(false),
                base: None,
            },
            vec![],
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(cr(&f.anna).await["state"], "open");
    let repo_id = repo.id.clone();
    let server = f.server.restart().await;
    // Nobody asks: the server looks at what is armed when it starts.
    for _ in 0..200 {
        let c = server
            .state
            .store
            .change_request(&repo_id, 1)
            .await
            .unwrap()
            .unwrap();
        if c.state == lorx_db::CrState::Merged {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never merged after the restart");
}

/// Marks request #1 ready in the database alone, as if the server stopped before looking.
async fn ready_quietly(server: &TestServer) -> (lorx_core::Repo, lorx_db::ChangeRequest) {
    let store = &server.state.store;
    let repo = store.repo_by_slug("anna", "app").await.unwrap().unwrap();
    let c = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    store
        .edit_change_request(
            &c.id,
            c.author_id.as_deref().unwrap(),
            lorx_db::CrEdit {
                title: None,
                body: None,
                draft: Some(false),
                base: None,
            },
            vec![],
        )
        .await
        .unwrap();
    (repo, c)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_waits_for_a_merge_under_way_and_then_finds_it_merged() {
    // Armed as a draft (so nothing merges it yet), then ready with nothing having looked.
    let f = fixture(true).await;
    arm(&f.anna, json!({ "method": "squash" })).await;
    let (_, c) = ready_quietly(&f.server).await;
    // A merge that has taken the request holds it...
    let held = lorx_server::auto_merge::lock(&c.id).await;
    let anna = f.anna.clone();
    let cancel = tokio::spawn(async move {
        anna.send(
            Method::DELETE,
            "/api/v1/repos/anna/app/crs/1/auto-merge",
            None,
        )
        .await
        .json::<Value>()
        .await
        .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        !cancel.is_finished(),
        "the cancel did not wait for the merge"
    );
    // ... and finishes it.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs/1/merge",
            json!({ "method": "squash" }),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    drop(held);
    // The cancel, after it, finds it merged, and nothing to disarm.
    let c = cancel.await.unwrap();
    assert_eq!(c["state"], "merged", "{c}");
    assert!(
        !c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "auto_merge_disabled")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_that_comes_first_stops_a_merge_waiting_behind_it() {
    let f = fixture(true).await;
    arm(&f.anna, json!({ "method": "merge" })).await;
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    let (repo, c) = ready_quietly(&f.server).await;
    let held = lorx_server::auto_merge::lock(&c.id).await;
    // The cancel queues first, then a merge attempt behind it.
    let anna = f.anna.clone();
    let cancel = tokio::spawn(async move {
        anna.send(
            Method::DELETE,
            "/api/v1/repos/anna/app/crs/1/auto-merge",
            None,
        )
        .await
        .status()
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let state = f.server.state.clone();
    let merge = tokio::spawn(async move {
        lorx_server::auto_merge::consider(&state, &repo, 1).await;
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(held);
    assert_eq!(cancel.await.unwrap(), 200);
    merge.await.unwrap();
    // The attempt read the arming after the cancel: it did not merge.
    let c = cr(&f.anna).await;
    assert_eq!(c["state"], "open", "{c}");
    assert!(c["auto_merge"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missing_head_waits_and_merges_once_restored() {
    let f = fixture(false).await;
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    // The head branch goes away (a mistake), then the request is armed.
    f.work.run(&["push", "-q", "origin", ":feature"]);
    until(&f.anna, "seen deleted", |c| {
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "head_deleted")
    })
    .await;
    let res = arm(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(res.status(), 200);
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["state"], "open");
    assert!(
        !c["auto_merge"].is_null(),
        "disarmed over a branch that may come back: {c}"
    );
    // The timeline says why it waits, once however often it is looked at.
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "title": "Add b, again" })),
        )
        .await;
    until(&f.anna, "noted waiting", |c| {
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "auto_merge_waiting")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let c = cr(&f.anna).await;
    let waiting: Vec<&Value> = c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "auto_merge_waiting")
        .collect();
    assert_eq!(waiting.len(), 1, "{c}");
    assert!(
        waiting[0]["data"]["reason"]
            .as_str()
            .unwrap()
            .contains("gone")
    );
    // Restored, it merges with nobody looking.
    f.work.run(&["push", "-q", "origin", "feature"]);
    until(&f.anna, "merged", |c| c["state"] == "merged").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_repository_deleted_since_it_was_scheduled_is_left_alone() {
    let f = fixture(true).await;
    arm(&f.anna, json!({ "method": "merge" })).await;
    until(&f.anna, "checked", |c| c["mergeable"]["state"] == "clean").await;
    let (repo, _) = ready_quietly(&f.server).await;
    let store = &f.server.state.store;
    assert!(
        store
            .soft_delete_repo(&repo.id, chrono::Duration::days(7))
            .await
            .unwrap()
    );
    // Looked at with the repository as it was when the look was scheduled.
    lorx_server::auto_merge::consider(&f.server.state, &repo, 1).await;
    let c = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    assert_eq!(c.state, lorx_db::CrState::Open);
}
