//! HAL-1499: reverting a merged change request opens a new one whose branch takes the base
//! back to where it stood before the merge, whichever way it merged, and says so on the
//! original. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::StatusCode;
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

/// main has a.txt; `feature` adds b.txt and c.txt and changes a.txt; then main adds m.txt.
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
    write(&work, "a.txt", "a, changed\n");
    commit(&work, "add c, change a");
    work.run(&["push", "-q", "origin", "feature"]);
    work.run(&["switch", "-q", "main"]);
    write(&work, "m.txt", "m\n");
    commit(&work, "main moves on");
    work.run(&["push", "-q", "origin", "main"]);
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Add b and c" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, work }
}

fn tree(work: &Git, rev: &str) -> String {
    work.run(&["fetch", "-q", "origin"]);
    work.run(&["rev-parse", &format!("{rev}^{{tree}}")])
}

async fn revert(web: &WebClient, number: i64, body: Value) -> reqwest::Response {
    web.post(&format!("/api/v1/repos/anna/app/crs/{number}/revert"), body)
        .await
}

async fn merge(web: &WebClient, number: i64, method: &str) {
    let res = web
        .post(
            &format!("/api/v1/repos/anna/app/crs/{number}/merge"),
            json!({ "method": method }),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revert_takes_the_base_back_whichever_way_it_merged() {
    for method in ["merge", "squash", "rebase"] {
        let f = fixture().await;
        let before = tree(&f.work, "origin/main");
        merge(&f.anna, 1, method).await;
        let merged = f.work.run(&["rev-parse", "origin/main"]);
        let merged = {
            f.work.run(&["fetch", "-q", "origin"]);
            let now = f.work.run(&["rev-parse", "origin/main"]);
            assert_ne!(now, merged);
            now
        };
        let res = revert(&f.anna, 1, json!({})).await;
        assert_eq!(res.status(), 201, "{method}: {}", res.text().await.unwrap());
        let cr: Value = res.json().await.unwrap();
        assert_eq!(cr["number"], 2);
        assert_eq!(cr["title"], "Revert \"Add b and c\"");
        assert_eq!(cr["body"], "Reverts #1.");
        let head = cr["head"]["ref"].as_str().unwrap().to_owned();
        assert_eq!(head, format!("revert-1-{}", &merged[..7]), "{method}");
        assert_eq!(cr["base"]["ref"], "main");
        // One commit on top of the base, whose tree is the base's before the merge.
        let origin_head = format!("origin/{head}");
        assert_eq!(tree(&f.work, &origin_head), before, "{method}");
        assert_eq!(
            f.work
                .run(&["log", "--format=%P|%an|%s", "-1", &origin_head]),
            format!("{merged}|anna|Revert \"Add b and c\" (#1)")
        );
        // The original says so.
        let original: Value = f
            .anna
            .get("/api/v1/repos/anna/app/crs/1")
            .await
            .json()
            .await
            .unwrap();
        let timeline = original["timeline"].as_array().unwrap();
        let merged_entry = timeline.iter().find(|e| e["kind"] == "merged").unwrap();
        assert_eq!(merged_entry["data"]["sha"], merged.as_str());
        let opened = timeline
            .iter()
            .find(|e| e["kind"] == "revert_opened")
            .unwrap();
        assert_eq!(
            (opened["data"]["number"].as_i64(), opened["actor"].as_str()),
            (Some(2), Some("anna"))
        );
        // Merged, it takes main back.
        merge(&f.anna, 2, "merge").await;
        assert_eq!(tree(&f.work, "origin/main"), before, "{method}");
        // Now there is nothing left to revert.
        let res = revert(&f.anna, 1, json!({})).await;
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert_eq!(
            res.json::<Value>().await.unwrap()["error"]["code"],
            "nothing_to_revert"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_merge_made_by_a_push_reverts_too() {
    let f = fixture().await;
    let before = tree(&f.work, "origin/main");
    // Merged locally and pushed: the server sees the head land in the base.
    f.work.run(&["merge", "-q", "--no-edit", "origin/feature"]);
    f.work.run(&["push", "-q", "origin", "main"]);
    let mut state = Value::Null;
    for _ in 0..100 {
        state = f
            .anna
            .get("/api/v1/repos/anna/app/crs/1")
            .await
            .json::<Value>()
            .await
            .unwrap()["state"]
            .clone();
        if state == "merged" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(state, "merged");
    let res = revert(
        &f.anna,
        1,
        json!({ "title": "Back out b and c", "body": "It broke the build.", "draft": true }),
    )
    .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let cr: Value = res.json().await.unwrap();
    assert_eq!(
        (
            cr["title"].as_str(),
            cr["body"].as_str(),
            cr["state"].as_str()
        ),
        (
            Some("Back out b and c"),
            Some("Reverts #1.\n\nIt broke the build."),
            Some("draft")
        )
    );
    let head = format!("origin/{}", cr["head"]["ref"].as_str().unwrap());
    assert_eq!(tree(&f.work, &head), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_be_reverted_is_not() {
    let f = fixture().await;
    let bob = f.server.sign_up("bob").await;
    // Not merged yet.
    let res = revert(&f.anna, 1, json!({})).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "not_merged"
    );
    merge(&f.anna, 1, "squash").await;
    // No write access.
    assert_eq!(
        revert(&bob, 1, json!({})).await.status(),
        StatusCode::FORBIDDEN
    );
    // A bad title leaves no branch behind.
    let res = revert(&f.anna, 1, json!({ "title": "x".repeat(300) })).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    f.work.run(&["fetch", "-q", "--prune", "origin"]);
    assert!(!f.work.run(&["branch", "-r"]).contains("revert-"));
    // Later changes to the same lines: it says where.
    f.work.run(&["switch", "-q", "--detach", "origin/main"]);
    write(&f.work, "b.txt", "b, changed later\n");
    commit(&f.work, "change b");
    f.work.run(&["push", "-q", "origin", "HEAD:main"]);
    let res = revert(&f.anna, 1, json!({})).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "revert_conflicts");
    assert_eq!(body["error"]["fields"]["files"], "b.txt");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_revert_gets_a_branch_of_its_own() {
    let f = fixture().await;
    merge(&f.anna, 1, "merge").await;
    let first: Value = revert(&f.anna, 1, json!({})).await.json().await.unwrap();
    // The first is closed, not merged: the base still holds the change.
    let res = f
        .anna
        .post("/api/v1/repos/anna/app/crs/2/close", json!({}))
        .await;
    assert!(res.status().is_success());
    let res = revert(&f.anna, 1, json!({})).await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let second: Value = res.json().await.unwrap();
    assert_eq!(
        second["head"]["ref"].as_str().unwrap(),
        format!("{}-2", first["head"]["ref"].as_str().unwrap())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_that_carries_more_than_the_merge_reverts_only_the_change() {
    let f = fixture().await;
    // Unrelated work on main, then the merge, pushed together.
    write(&f.work, "u.txt", "unrelated\n");
    commit(&f.work, "unrelated");
    f.work.run(&["merge", "-q", "--no-edit", "origin/feature"]);
    f.work.run(&["push", "-q", "origin", "main"]);
    wait_merged(&f.anna, 1).await;
    let res = revert(&f.anna, 1, json!({})).await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let cr: Value = res.json().await.unwrap();
    let head = format!("origin/{}", cr["head"]["ref"].as_str().unwrap());
    f.work.run(&["fetch", "-q", "origin"]);
    // The change is gone; the unrelated work stays.
    assert_eq!(
        f.work.run(&["ls-tree", "--name-only", &head]),
        "README.md\na.txt\nm.txt\nu.txt"
    );
    assert_eq!(f.work.run(&["show", &format!("{head}:a.txt")]), "a");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_servers_merge_corrects_what_a_push_sync_recorded_first() {
    let f = fixture().await;
    let store = &f.server.state.store;
    let repo = store.repo_by_slug("anna", "app").await.unwrap().unwrap();
    let cr = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    let (x, u, m) = ("1".repeat(40), "2".repeat(40), "3".repeat(40));
    // The push's sync marks it first, from a stale base...
    assert!(
        store
            .mark_merged(&cr.id, Some((&x, &cr.head_sha)), &m, None, vec![])
            .await
            .unwrap()
    );
    // ...then the server's own merge, with the same result, says exactly what it brought in.
    assert!(
        !store
            .record_server_merge(&cr.id, (&u, &m), &m, None, vec![])
            .await
            .unwrap()
    );
    let cr = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    assert_eq!(cr.merged_change, Some((u.clone(), m.clone())));
    // Another result does not touch it.
    store
        .record_server_merge(&cr.id, (&x, &x), &x, None, vec![])
        .await
        .unwrap();
    let cr = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    assert_eq!(cr.merged_change, Some((u, m)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_merge_not_recorded_is_not_guessed_at() {
    let f = fixture().await;
    let store = &f.server.state.store;
    let repo = store.repo_by_slug("anna", "app").await.unwrap().unwrap();
    let cr = store.change_request(&repo.id, 1).await.unwrap().unwrap();
    // Merged as a plain commit (the head itself), before what merges bring in was kept.
    store
        .mark_merged(&cr.id, None, &cr.head_sha, None, vec![])
        .await
        .unwrap();
    let res = revert(&f.anna, 1, json!({})).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "revert_unknown"
    );
}

async fn wait_merged(web: &WebClient, number: i64) {
    for _ in 0..100 {
        let cr: Value = web
            .get(&format!("/api/v1/repos/anna/app/crs/{number}"))
            .await
            .json()
            .await
            .unwrap();
        if cr["state"] == "merged" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("#{number} never merged");
}
