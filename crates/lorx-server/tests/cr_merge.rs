//! HAL-1437: merging change requests. Each strategy gives the tree the equivalent local git
//! command gives; a conflicting request cannot merge and says which files; merging pushes to
//! the base like anyone's push. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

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

/// main has a.txt; `feature` adds b.txt and c.txt in two commits; then main adds m.txt.
/// Change request #1 from feature to main.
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
    write(&work, "a.txt", "a\n");
    commit(&work, "a");
    work.run(&["push", "-q", "origin", "main"]);
    work.run(&["switch", "-qc", "feature"]);
    write(&work, "b.txt", "b\n");
    commit(&work, "add b");
    write(&work, "c.txt", "c\n");
    commit(&work, "add c");
    work.run(&["push", "-q", "origin", "feature"]);
    work.run(&["switch", "-q", "main"]);
    write(&work, "m.txt", "m\n");
    commit(&work, "main moves on");
    work.run(&["push", "-q", "origin", "main"]);
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Add b and c", "body": "Two files." }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, work }
}

async fn merge(web: &WebClient, body: Value) -> reqwest::Response {
    web.post("/api/v1/repos/anna/app/crs/1/merge", body).await
}

/// The tree a local git command leaves, then everything put back.
fn local_tree(work: &Git, how: &[&[&str]]) -> String {
    work.run(&["fetch", "-q", "origin"]);
    work.run(&["switch", "-q", "--detach", "origin/main"]);
    for cmd in how {
        work.run(cmd);
    }
    let tree = work.run(&["rev-parse", "HEAD^{tree}"]);
    work.run(&["reset", "-q", "--hard"]);
    work.run(&["switch", "-q", "main"]);
    tree
}

async fn merged_state(anna: &WebClient) -> Value {
    anna.get("/api/v1/repos/anna/app/crs/1")
        .await
        .json()
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_merge_commit_is_git_merge_no_ff() {
    let f = fixture().await;
    let want = local_tree(
        &f.work,
        &[&["merge", "-q", "--no-ff", "--no-edit", "origin/feature"]],
    );
    let (base, head) = (
        f.work.run(&["rev-parse", "origin/main"]),
        f.work.run(&["rev-parse", "origin/feature"]),
    );
    let res = merge(&f.anna, json!({ "method": "merge", "head_sha": head })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let sha = res.json::<Value>().await.unwrap()["merge_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    f.work.run(&["fetch", "-q", "origin"]);
    assert_eq!(f.work.run(&["rev-parse", "origin/main"]), sha);
    assert_eq!(f.work.run(&["rev-parse", &format!("{sha}^{{tree}}")]), want);
    assert_eq!(
        f.work.run(&["log", "-1", "--format=%P|%an|%s", &sha]),
        format!("{base} {head}|anna|Merge change request #1 from feature")
    );
    let c = merged_state(&f.anna).await;
    assert_eq!(
        (
            c["state"].as_str(),
            c["merged_by"].as_str(),
            c["merge_sha"].as_str()
        ),
        (Some("merged"), Some("anna"), Some(sha.as_str()))
    );
    // Pushed to the base like anyone's push: recorded, and a push event.
    let events = f.server.state.store.events_after(0, 1000).await.unwrap();
    let push = events
        .iter()
        .rev()
        .find(|e| e.kind == "push")
        .map(|e| serde_json::from_str::<Value>(&e.payload).unwrap())
        .unwrap();
    assert_eq!(
        (
            push["ref"].as_str(),
            push["after"].as_str(),
            push["pusher"].as_str()
        ),
        (Some("refs/heads/main"), Some(sha.as_str()), Some("anna"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_squash_is_git_merge_squash_by_the_changes_author() {
    let f = fixture().await;
    let want = local_tree(
        &f.work,
        &[
            &["merge", "-q", "--squash", "origin/feature"],
            &["commit", "-qm", "squash"],
        ],
    );
    let base = f.work.run(&["rev-parse", "origin/main"]);
    let res = merge(
        &f.anna,
        json!({ "method": "squash", "delete_branch": true }),
    )
    .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let out: Value = res.json().await.unwrap();
    let sha = out["merge_sha"].as_str().unwrap().to_owned();
    assert_eq!(out["branch_deleted"], true);
    f.work.run(&["fetch", "-q", "--prune", "origin"]);
    assert_eq!(f.work.run(&["rev-parse", &format!("{sha}^{{tree}}")]), want);
    assert_eq!(
        f.work.run(&["log", "-1", "--format=%P|%an|%cn|%s", &sha]),
        format!("{base}|anna|anna|Add b and c (#1)")
    );
    // The head branch is gone.
    assert!(
        !f.work
            .output(&["rev-parse", "--verify", "-q", "origin/feature"])
            .status
            .success()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rebase_is_git_rebase_commit_by_commit() {
    let f = fixture().await;
    let want = local_tree(&f.work, &[&["cherry-pick", "origin/main..origin/feature"]]);
    let base = f.work.run(&["rev-parse", "origin/main"]);
    let res = merge(&f.anna, json!({ "method": "rebase" })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let sha = res.json::<Value>().await.unwrap()["merge_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    f.work.run(&["fetch", "-q", "origin"]);
    assert_eq!(f.work.run(&["rev-parse", &format!("{sha}^{{tree}}")]), want);
    // The two commits, in order, on top of the base; linear.
    let log = f
        .work
        .run(&["log", "--format=%s|%P", &format!("{base}..{sha}")]);
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 2, "{log}");
    assert!(lines[0].starts_with("add c|"));
    assert!(lines[1].starts_with(&format!("add b|{base}")));
    assert_eq!(merged_state(&f.anna).await["state"], "merged");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_merge_does_not() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    // No write access.
    assert_eq!(
        merge(&bob, json!({ "method": "merge" })).await.status(),
        StatusCode::FORBIDDEN
    );
    // A strategy that does not exist.
    assert_eq!(
        merge(&f.anna, json!({ "method": "octopus" }))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // A head that moved since the caller looked.
    let res = merge(
        &f.anna,
        json!({ "method": "merge", "head_sha": "0".repeat(40) }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(res.json::<Value>().await.unwrap()["error"]["code"], "moved");
    // A draft.
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "draft": true })),
        )
        .await;
    let res = merge(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(res.json::<Value>().await.unwrap()["error"]["code"], "draft");
    f.anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "draft": false })),
        )
        .await;
    // Conflicts: the files are named, and main does not move.
    f.work.run(&["switch", "-q", "main"]);
    write(&f.work, "b.txt", "main's b\n");
    commit(&f.work, "main's b");
    f.work.run(&["push", "-q", "origin", "main"]);
    let main_before = f.work.run(&["rev-parse", "main"]);
    let res = merge(&f.anna, json!({ "method": "squash" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "conflicts");
    assert!(
        body["error"]["fields"]["files"]
            .as_str()
            .unwrap()
            .contains("b.txt")
    );
    f.work.run(&["fetch", "-q", "origin"]);
    assert_eq!(f.work.run(&["rev-parse", "origin/main"]), main_before);
    // A rebase whose commits do not replay: the same answer, without moving anything.
    let res = merge(&f.anna, json!({ "method": "rebase" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(merged_state(&f.anna).await["state"], "open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_base_that_changes_only_through_change_requests_takes_the_merge() {
    let f = fixture().await;
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/rules",
            json!({ "pattern": "main", "require_change_request": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    // A direct push is refused...
    f.work.run(&["switch", "-q", "main"]);
    write(&f.work, "direct.txt", "x\n");
    commit(&f.work, "direct");
    assert!(
        !f.work
            .output(&["push", "-q", "origin", "main"])
            .status
            .success()
    );
    // ...a change request's merge is not.
    let res = merge(&f.anna, json!({ "method": "merge" })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_head_with_a_merge_commit_merges_but_does_not_rebase() {
    let f = fixture().await;
    // The head takes main in: a merge commit, as a conflict resolved on the server makes.
    f.work.run(&["switch", "-q", "feature"]);
    f.work.run(&["merge", "-q", "--no-edit", "main"]);
    f.work.run(&["push", "-q", "origin", "feature"]);
    let res = merge(&f.anna, json!({ "method": "rebase" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "rebase_merge_commits"
    );
    let res = merge(&f.anna, json!({ "method": "squash" })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rebase_works_from_the_branches_as_they_are_not_as_last_synced() {
    let f = fixture().await;
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let stored = f
        .server
        .state
        .store
        .change_request(&repo.id, 1)
        .await
        .unwrap()
        .unwrap()
        .merge_base_sha;
    // main rewrites a line twice: replaying its first rewrite onto the second conflicts.
    f.work.run(&["switch", "-q", "main"]);
    write(&f.work, "a.txt", "a2\n");
    commit(&f.work, "a2");
    write(&f.work, "a.txt", "a3\n");
    commit(&f.work, "a3");
    f.work.run(&["push", "-q", "origin", "main"]);
    // The head rebased onto main, moved on the server behind the sync's back: the stored merge
    // base is now stale, and a range from it takes in main's own commits.
    f.work.run(&["switch", "-q", "feature"]);
    f.work.run(&["rebase", "-q", "main"]);
    let head = f.work.run(&["rev-parse", "HEAD"]);
    // Its objects arrive on another branch, which no request follows.
    f.work
        .run(&["push", "-q", "origin", "HEAD:refs/heads/side"]);
    f.work.run(&["switch", "-q", "main"]);
    Git::new(f.server.state.data.repo(&repo.id)).run(&["update-ref", "refs/heads/feature", &head]);
    let base = f.work.run(&["rev-parse", "main"]);
    assert_ne!(stored, base);
    let res = merge(&f.anna, json!({ "method": "rebase", "head_sha": head })).await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let sha = res.json::<Value>().await.unwrap()["merge_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    f.work.run(&["fetch", "-q", "origin"]);
    // Only the change's own two commits, once each.
    assert_eq!(
        f.work
            .run(&["log", "--format=%s", &format!("{base}..{sha}")]),
        "add c\nadd b"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_merge_the_base_already_holds_is_recorded_even_if_closed_meanwhile() {
    let f = fixture().await;
    let repo = f
        .server
        .state
        .store
        .repo_by_slug("anna", "app")
        .await
        .unwrap()
        .unwrap();
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/crs/1/close", json!({}))
        .await;
    assert!(res.status().is_success(), "{}", res.status());
    let store = &f.server.state.store;
    let cr = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    // A plain mark does not merge a closed request; the server's own merge, which the base
    // already holds, does.
    assert!(
        !store
            .mark_merged(&cr.id, None, &"1".repeat(40), None, vec![])
            .await
            .unwrap()
    );
    assert!(
        store
            .record_server_merge(
                &cr.id,
                (&cr.base_sha, &"1".repeat(40)),
                &"1".repeat(40),
                None,
                vec![]
            )
            .await
            .unwrap()
    );
    assert_eq!(merged_state(&f.anna).await["state"], "merged");
    // Once merged, it stays as it was.
    assert!(
        !store
            .record_server_merge(
                &cr.id,
                (&cr.base_sha, &"2".repeat(40)),
                &"2".repeat(40),
                None,
                vec![]
            )
            .await
            .unwrap()
    );
    assert_eq!(merged_state(&f.anna).await["merge_sha"], "1".repeat(40));
}
