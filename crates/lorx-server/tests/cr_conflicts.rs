//! HAL-1497: mergeability and conflicts. A change request knows within seconds of a push
//! whether it merges cleanly; its conflicts come with every side's text; resolving them in the
//! browser writes the same merge commit tree local git makes from the same resolution, and the
//! request is clean again. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::time::{Duration, Instant};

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

fn commit_push(work: &Git, msg: &str) -> String {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", msg]);
    work.run(&["push", "-q", "origin", "HEAD"]);
    work.run(&["rev-parse", "HEAD"])
}

/// main has `f.txt` and `gone.txt`; `feature` changes f.txt's line 2 and gone.txt; change
/// request #1 from feature to main.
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
    write(&work, "f.txt", "one\ntwo\nthree\n");
    write(&work, "gone.txt", "keep me\n");
    commit_push(&work, "base");
    work.run(&["switch", "-qc", "feature"]);
    write(&work, "f.txt", "one\nTWO (feature)\nthree\n");
    write(&work, "gone.txt", "keep me, changed\n");
    commit_push(&work, "feature");
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Feature" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    Fixture { server, anna, work }
}

async fn mergeable_until(anna: &WebClient, want: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let c: Value = anna
            .get("/api/v1/repos/anna/app/crs/1")
            .await
            .json()
            .await
            .unwrap();
        if c["mergeable"]["state"] == want {
            return c;
        }
        assert!(
            Instant::now() < deadline,
            "never {want}: {}",
            c["mergeable"]
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// On main: f.txt's line 2 changed another way, gone.txt deleted.
fn conflict_on_main(work: &Git) {
    work.run(&["switch", "-q", "main"]);
    write(work, "f.txt", "one\nTWO (main)\nthree\n");
    work.run(&["rm", "-q", "gone.txt"]);
    commit_push(work, "main disagrees");
    work.run(&["switch", "-q", "feature"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conflicts_show_within_seconds_with_every_sides_text() {
    let f = fixture().await;
    let c = mergeable_until(&f.anna, "clean").await;
    assert_eq!(c["mergeable"]["conflicts"], json!([]));

    let pushed = Instant::now();
    conflict_on_main(&f.work);
    let c = mergeable_until(&f.anna, "conflicts").await;
    assert!(pushed.elapsed() < Duration::from_secs(5));
    assert_eq!(c["mergeable"]["conflicts"], json!(["f.txt", "gone.txt"]));
    let events = f.server.state.store.events_after(0, 1000).await.unwrap();
    assert!(
        events
            .iter()
            .any(|e| e.kind == "change_request_mergeability")
    );

    let res = f.anna.get("/api/v1/repos/anna/app/crs/1/conflicts").await;
    assert_eq!(res.status(), 200);
    let x: Value = res.json().await.unwrap();
    assert_eq!(x["state"], "conflicts");
    let file = x["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "f.txt")
        .unwrap();
    assert_eq!(file["base"], "one\ntwo\nthree\n");
    assert_eq!(file["ours"], "one\nTWO (feature)\nthree\n");
    assert_eq!(file["theirs"], "one\nTWO (main)\nthree\n");
    assert!(file["merged"].as_str().unwrap().contains("<<<<<<<"));
    assert_eq!(
        file["hunks"],
        json!([{ "line": 2, "ours": ["TWO (feature)"], "base": ["two"], "theirs": ["TWO (main)"] }])
    );
    // Deleted on main, changed on the head: its main side is absent.
    let gone = x["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "gone.txt")
        .unwrap();
    assert!(gone["theirs"].is_null());
    assert_eq!(gone["ours"], "keep me, changed\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resolving_in_the_browser_makes_the_tree_local_git_makes() {
    let f = fixture().await;
    conflict_on_main(&f.work);
    mergeable_until(&f.anna, "conflicts").await;
    let x: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/1/conflicts")
        .await
        .json()
        .await
        .unwrap();
    let (head, base) = (
        x["head_sha"].as_str().unwrap().to_owned(),
        x["base_sha"].as_str().unwrap().to_owned(),
    );
    let resolved_f = "one\nTWO (both)\nthree\n";

    // The same resolution by hand, locally: the tree to match.
    f.work.run(&["fetch", "-q", "origin"]);
    let out = f.work.output(&["merge", "--no-edit", "origin/main"]);
    assert!(!out.status.success(), "it conflicts locally too");
    write(&f.work, "f.txt", resolved_f);
    f.work.run(&["rm", "-q", "gone.txt"]);
    f.work.run(&["add", "-A"]);
    let want_tree = f.work.run(&["write-tree"]);
    f.work.run(&["merge", "--abort"]);

    let bad = [
        (
            json!([{ "path": "f.txt", "content": resolved_f }]),
            "gone.txt left unresolved",
        ),
        (
            json!([{ "path": "f.txt", "content": "<<<<<<< ours\nx\n>>>>>>> theirs\n" }, { "path": "gone.txt", "delete": true }]),
            "markers left",
        ),
        (
            json!([{ "path": "f.txt", "content": resolved_f }, { "path": "gone.txt", "delete": true }, { "path": "README.md", "content": "x" }]),
            "a file that does not conflict",
        ),
    ];
    for (files, why) in bad {
        let res = f
            .anna
            .post(
                "/api/v1/repos/anna/app/crs/1/resolve",
                json!({ "head_sha": head, "base_sha": base, "files": files }),
            )
            .await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{why}");
    }
    // Against a head that has moved since: refused.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs/1/resolve",
            json!({ "head_sha": base, "base_sha": base, "files": [] }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    // Someone who cannot write to the code: refused.
    let bob = f.server.sign_up("bob").await;
    let files =
        json!([{ "path": "f.txt", "content": resolved_f }, { "path": "gone.txt", "delete": true }]);
    let res = bob
        .post(
            "/api/v1/repos/anna/app/crs/1/resolve",
            json!({ "head_sha": head, "base_sha": base, "files": files }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs/1/resolve",
            json!({ "head_sha": head, "base_sha": base, "files": files }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let commit = res.json::<Value>().await.unwrap()["commit"]
        .as_str()
        .unwrap()
        .to_owned();
    f.work.run(&["fetch", "-q", "origin"]);
    assert_eq!(f.work.run(&["rev-parse", "origin/feature"]), commit);
    assert_eq!(
        f.work.run(&["rev-parse", &format!("{commit}^{{tree}}")]),
        want_tree
    );
    assert_eq!(
        f.work.run(&["log", "-1", "--format=%P %an", &commit]),
        format!("{head} {base} anna")
    );
    // A new revision, and clean again.
    let c = mergeable_until(&f.anna, "clean").await;
    assert_eq!(c["head"]["sha"], commit.as_str());
    // The push was recorded like any other.
    let history: Value = f
        .anna
        .get("/api/v1/repos/anna/app/refs/history?name=refs/heads/feature")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(history["items"][0]["after"], commit.as_str());
    assert_eq!(history["items"][0]["pusher"], "anna");
}

/// Loose and packed object files in the repository's object store.
fn object_files(server: &TestServer, repo_id: &str) -> usize {
    let dir = server.state.data.repo(repo_id).join("objects");
    walk(&dir)
}

fn walk(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    let p = e.path();
                    if p.is_dir() { walk(&p) } else { 1 }
                })
                .sum()
        })
        .unwrap_or(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn looking_at_conflicts_writes_nothing_into_the_repository() {
    let f = fixture().await;
    conflict_on_main(&f.work);
    mergeable_until(&f.anna, "conflicts").await;
    let repo: Value = f
        .anna
        .get("/api/v1/repos/anna/app")
        .await
        .json()
        .await
        .unwrap();
    let id = repo["id"].as_str().unwrap().to_owned();
    let before = object_files(&f.server, &id);
    for _ in 0..3 {
        let res = f.anna.get("/api/v1/repos/anna/app/crs/1/conflicts").await;
        assert_eq!(res.status(), 200);
    }
    assert_eq!(object_files(&f.server, &id), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_protected_head_is_not_written_through_resolving() {
    let f = fixture().await;
    conflict_on_main(&f.work);
    mergeable_until(&f.anna, "conflicts").await;
    // feature changes only through change requests: resolving pushes to it, so no.
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/rules",
            json!({ "pattern": "feature", "require_change_request": true }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let x: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/1/conflicts")
        .await
        .json()
        .await
        .unwrap();
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs/1/resolve",
            json!({ "head_sha": x["head_sha"], "base_sha": x["base_sha"], "files": [
                { "path": "f.txt", "content": "one\nx\nthree\n" }, { "path": "gone.txt", "delete": true } ] }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "refused"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn binary_files_resolve_by_a_side_and_marker_like_text_is_text() {
    let f = fixture().await;
    // Both sides change a binary, executable file and a file whose own text looks like markers.
    let own = "<<<<<<< this is documentation\nabout markers\n>>>>>>> end\n";
    f.work.run(&["switch", "-q", "main"]);
    std::fs::write(f.work.dir().join("logo.bin"), [0u8, 1, 2]).unwrap();
    write(&f.work, "doc.txt", &format!("{own}v1\n"));
    commit_push(&f.work, "binary and doc");
    f.work.run(&["switch", "-q", "feature"]);
    f.work.run(&["merge", "-q", "--no-edit", "main"]);
    std::fs::write(f.work.dir().join("logo.bin"), [0u8, 9, 9]).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            f.work.dir().join("logo.bin"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    write(&f.work, "doc.txt", &format!("{own}v2 feature\n"));
    f.work.run(&["add", "logo.bin", "doc.txt"]);
    f.work.run(&["commit", "-qm", "feature side"]);
    f.work.run(&["push", "-q", "origin", "HEAD"]);
    let head_logo = f.work.run(&["rev-parse", "HEAD:logo.bin"]);
    f.work.run(&["switch", "-q", "main"]);
    std::fs::write(f.work.dir().join("logo.bin"), [0u8, 7, 7]).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            f.work.dir().join("logo.bin"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
    }
    write(&f.work, "doc.txt", &format!("{own}v2 main\n"));
    commit_push(&f.work, "main side");
    let c = mergeable_until(&f.anna, "conflicts").await;
    assert!(
        c["mergeable"]["conflicts"]
            .as_array()
            .unwrap()
            .contains(&json!("logo.bin"))
    );
    let x: Value = f
        .anna
        .get("/api/v1/repos/anna/app/crs/1/conflicts")
        .await
        .json()
        .await
        .unwrap();
    let logo = x["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "logo.bin")
        .unwrap();
    assert_eq!(logo["binary"], true);
    let mut files = vec![
        json!({ "path": "logo.bin", "take": "ours" }),
        json!({ "path": "doc.txt", "content": format!("{own}v2 both\n") }),
    ];
    for other in x["files"].as_array().unwrap() {
        let p = other["path"].as_str().unwrap();
        if p != "logo.bin" && p != "doc.txt" {
            files.push(json!({ "path": p, "take": "ours" }));
        }
    }
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs/1/resolve",
            json!({ "head_sha": x["head_sha"], "base_sha": x["base_sha"], "files": files }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let commit = res.json::<Value>().await.unwrap()["commit"]
        .as_str()
        .unwrap()
        .to_owned();
    f.work.run(&["fetch", "-q", "origin"]);
    // The head's bytes and its executable bit.
    let entry = f.work.run(&["ls-tree", &commit, "logo.bin"]);
    assert!(entry.starts_with("100755"), "{entry}");
    assert_eq!(
        f.work.run(&["rev-parse", &format!("{commit}:logo.bin")]),
        head_logo
    );
    assert_eq!(
        f.work
            .run(&["cat-file", "-p", &format!("{commit}:doc.txt")]),
        format!("{own}v2 both").trim_end()
    );
}
