//! HAL-1435: change requests. Opened from one branch to another, compared against the merge
//! base exactly as `git diff base...head` compares them, a revision per push to the head, and
//! the base, deletions and merges followed from pushes. Runs on SQLite, and on Postgres when
//! LORX_TEST_PG_URL is set.

use std::collections::BTreeSet;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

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
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write", "change_requests": "write" } }))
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
    Fixture { server, anna, work }
}

fn write(work: &Git, file: &str, text: &[u8]) {
    let path = work.dir().join(file);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

fn commit(work: &Git, message: &str) -> String {
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", message]);
    work.run(&["rev-parse", "HEAD"])
}

/// main with a few files; `feature` branched from it adds, deletes, renames, modifies and
/// adds a binary file; then main moves on, so the merge base is not main's tip.
fn branches(work: &Git) {
    let long: String = (1..=40)
        .map(|i| format!("line {i} of a file that moves\n"))
        .collect();
    write(work, "src/moved.txt", long.as_bytes());
    write(work, "old.txt", b"to be deleted\n");
    write(work, "changed.txt", b"one\ntwo\nthree\n");
    commit(work, "files on main");
    work.run(&["push", "-q", "origin", "main"]);
    work.run(&["switch", "-qc", "feature"]);
    write(work, "added.txt", b"new\n");
    work.run(&["rm", "-q", "old.txt"]);
    work.run(&["mv", "src/moved.txt", "src/renamed.txt"]);
    write(work, "changed.txt", b"one\n2\nthree\nfour\n");
    write(
        work,
        "logo.png",
        &[0x89, b'P', b'N', b'G', 0, 1, 2, 3, 0, 0, 255],
    );
    commit(work, "the change");
    work.run(&["push", "-q", "origin", "feature"]);
    work.run(&["switch", "-q", "main"]);
    write(work, "main-only.txt", b"main moved on\n");
    commit(work, "main moves on");
    work.run(&["push", "-q", "origin", "main"]);
}

async fn open(anna: &WebClient, head: &str, title: &str) -> reqwest::Response {
    anna.post(
        "/api/v1/repos/anna/app/crs",
        json!({ "head": head, "title": title, "body": "why" }),
    )
    .await
}

async fn cr(anna: &WebClient, n: i64) -> Value {
    let res = anna.get(&format!("/api/v1/repos/anna/app/crs/{n}")).await;
    assert_eq!(res.status(), 200);
    res.json().await.unwrap()
}

/// Waits for the change-request consumer to catch up with a push.
async fn until(anna: &WebClient, n: i64, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let c = cr(anna, n).await;
        if ok(&c) {
            return c;
        }
        assert!(std::time::Instant::now() < deadline, "{what}: {c}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// `(status, path, old_path, additions, deletions)` per file, as git sees `base...head`.
fn git_view(work: &Git, range: &str) -> BTreeSet<(String, String, String, String, String)> {
    let status = work.run(&["diff", "--name-status", "-M", range]);
    let numstat = work.run(&["diff", "--numstat", "-M", range]);
    let mut counts = std::collections::HashMap::new();
    for line in numstat.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        // Renames read `old => new` or `{a => b}/c`; the path after the arrow is the new one.
        let path = parts[2].to_owned();
        let new_path = if path.contains(" => ") {
            if let (Some(open), Some(close)) = (path.find('{'), path.find('}')) {
                let inner = &path[open + 1..close];
                let to = inner.split(" => ").nth(1).unwrap_or("");
                format!("{}{}{}", &path[..open], to, &path[close + 1..]).replace("//", "/")
            } else {
                path.split(" => ").nth(1).unwrap().to_owned()
            }
        } else {
            path
        };
        let (a, d) = if parts[0] == "-" {
            ("0".to_owned(), "0".to_owned())
        } else {
            (parts[0].to_owned(), parts[1].to_owned())
        };
        counts.insert(new_path, (a, d));
    }
    status
        .lines()
        .map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let (kind, old, path) = match parts[0].chars().next().unwrap() {
                'A' => ("added", String::new(), parts[1].to_owned()),
                'D' => ("deleted", String::new(), parts[1].to_owned()),
                'M' => ("modified", String::new(), parts[1].to_owned()),
                'R' => ("renamed", parts[1].to_owned(), parts[2].to_owned()),
                other => panic!("unexpected status {other}"),
            };
            let (a, d) = counts.get(&path).cloned().unwrap_or_default();
            (kind.to_owned(), path, old, a, d)
        })
        .collect()
}

fn lorx_view(files: &Value) -> BTreeSet<(String, String, String, String, String)> {
    files["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["status"].as_str().unwrap().to_owned(),
                f["path"].as_str().unwrap().to_owned(),
                f["old_path"].as_str().unwrap_or("").to_owned(),
                f["additions"].to_string(),
                f["deletions"].to_string(),
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_request_compares_against_the_merge_base_as_git_does() {
    let Fixture {
        server: _s,
        anna,
        work,
    } = fixture().await;
    branches(&work);
    work.run(&["fetch", "-q", "origin"]);

    let res = open(&anna, "feature", "The change").await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["number"], 1);
    assert_eq!(c["state"], "open");
    assert_eq!(c["author"], "anna");
    assert_eq!(c["base"]["ref"], "main");
    assert_eq!(c["head"]["sha"], work.run(&["rev-parse", "origin/feature"]));
    assert_eq!(
        c["merge_base"],
        work.run(&["merge-base", "origin/main", "origin/feature"])
    );
    assert_eq!(c["revisions"].as_array().unwrap().len(), 1);
    assert_eq!(c["timeline"][0]["kind"], "opened");

    // Files: exactly git's three-dot diff, main's own later change excluded.
    let files: Value = anna
        .get("/api/v1/repos/anna/app/crs/1/files")
        .await
        .json()
        .await
        .unwrap();
    let want = git_view(&work, "origin/main...origin/feature");
    assert_eq!(lorx_view(&files), want, "{files}");
    assert!(
        want.iter().any(|f| f.0 == "renamed") && want.iter().any(|f| f.0 == "deleted"),
        "the fixture covers renames and deletions: {want:?}"
    );
    let png = files["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "logo.png")
        .unwrap();
    assert_eq!(png["binary"], true);
    assert!(
        !files["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "main-only.txt")
    );

    // Commits: what the head has that the base does not, oldest first.
    let commits: Value = anna
        .get("/api/v1/repos/anna/app/crs/1/commits")
        .await
        .json()
        .await
        .unwrap();
    let want: Vec<String> = work
        .run(&["rev-list", "--reverse", "origin/main..origin/feature"])
        .lines()
        .map(str::to_owned)
        .collect();
    let got: Vec<String> = commits["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["sha"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(got, want);
    assert_eq!(commits["total"], want.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_push_to_the_head_is_a_revision_with_its_own_diff_and_event() {
    let Fixture { server, anna, work } = fixture().await;
    branches(&work);
    assert_eq!(open(&anna, "feature", "The change").await.status(), 201);
    let first_head = cr(&anna, 1).await["head"]["sha"]
        .as_str()
        .unwrap()
        .to_owned();

    work.run(&["switch", "-q", "feature"]);
    write(&work, "second.txt", b"more\n");
    let second = commit(&work, "second push");
    work.run(&["push", "-q", "origin", "feature"]);
    let c = until(&anna, 1, "the push makes revision 2", |c| {
        c["revisions"].as_array().unwrap().len() == 2
    })
    .await;
    assert_eq!(c["head"]["sha"], second.as_str());
    let rev = &c["revisions"][1];
    assert_eq!(
        (
            rev["number"].as_i64(),
            rev["head_sha"].as_str(),
            rev["pushed_by"].as_str()
        ),
        (Some(2), Some(second.as_str()), Some("anna"))
    );
    assert!(
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "revision")
    );

    // Revision 1 is still there to look at; since revision 1, only the new file.
    let r1: Value = anna
        .get("/api/v1/repos/anna/app/crs/1/files?revision=1")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r1["to"], first_head.as_str());
    assert!(
        !r1["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "second.txt")
    );
    let since: Value = anna
        .get("/api/v1/repos/anna/app/crs/1/files?since_revision=1")
        .await
        .json()
        .await
        .unwrap();
    let paths: Vec<&str> = since["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["second.txt"]);

    // Opening and updating reached the outbox.
    let events = server.state.store.events_after(0, 1000).await.unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"change_request_opened"), "{kinds:?}");
    assert!(kinds.contains(&"change_request_updated"), "{kinds:?}");

    // A force-push is a revision too, marked as such.
    work.run(&["commit", "-q", "--amend", "-m", "second push, amended"]);
    let amended = work.run(&["rev-parse", "HEAD"]);
    work.run(&["push", "-q", "-f", "origin", "feature"]);
    let c = until(&anna, 1, "the force-push makes revision 3", |c| {
        c["revisions"].as_array().unwrap().len() == 3
    })
    .await;
    assert_eq!(c["revisions"][2]["head_sha"], amended.as_str());
    assert_eq!(c["revisions"][2]["forced"], true);

    // Deleting the head marks the request, which stays open; pushing it again restores it.
    work.run(&["push", "-q", "origin", ":feature"]);
    let c = until(&anna, 1, "the head is marked deleted", |c| {
        c["head"]["deleted"] == true
    })
    .await;
    assert_eq!(c["state"], "open");
    work.run(&["push", "-q", "origin", "feature"]);
    let c = until(&anna, 1, "the head is back", |c| {
        c["head"]["deleted"] == false
    })
    .await;
    assert_eq!(
        c["revisions"].as_array().unwrap().len(),
        3,
        "the same head again is no new revision"
    );
    assert!(
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "head_restored")
    );

    // Pushing the head into the base merges the request, by whoever pushed.
    work.run(&["switch", "-q", "main"]);
    work.run(&["merge", "-q", "--no-edit", "feature"]);
    let merge = work.run(&["rev-parse", "HEAD"]);
    work.run(&["push", "-q", "origin", "main"]);
    let c = until(&anna, 1, "the request is merged", |c| {
        c["state"] == "merged"
    })
    .await;
    assert_eq!(c["merged_by"], "anna");
    assert_eq!(c["merge_sha"], merge.as_str());
    assert!(
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "merged")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn opening_is_checked_and_one_request_per_pair() {
    let Fixture {
        server: _s,
        anna,
        work,
    } = fixture().await;
    branches(&work);
    // Nothing new: a branch at main's tip.
    work.run(&["push", "-q", "origin", "main:same"]);
    for (head, why) in [
        ("same", "no commits"),
        ("nope", "no such branch"),
        ("main", "same as base"),
    ] {
        let res = open(&anna, head, "x").await;
        assert_eq!(
            res.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{why}: {}",
            res.text().await.unwrap()
        );
    }
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "" }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    assert_eq!(open(&anna, "feature", "First").await.status(), 201);
    let res = open(&anna, "feature", "Again").await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "change_request_exists");
    assert!(body["error"]["message"].as_str().unwrap().contains("#1"));

    // Two at once for the same pair: one of them wins.
    work.run(&["push", "-q", "origin", "feature:other"]);
    let (a, b) = tokio::join!(open(&anna, "other", "a"), open(&anna, "other", "b"));
    let mut codes = [a.status().as_u16(), b.status().as_u16()];
    codes.sort();
    assert_eq!(codes, [201, 409]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn editing_closing_reopening_and_listing() {
    let Fixture { server, anna, work } = fixture().await;
    branches(&work);
    work.run(&["push", "-q", "origin", "feature:second"]);
    assert_eq!(
        open(&anna, "feature", "Fix the login flow").await.status(),
        201
    );
    assert_eq!(open(&anna, "second", "Tidy the docs").await.status(), 201);

    let res = anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "title": "Fix the sign-in flow", "draft": true, "body": "details" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let c: Value = res.json().await.unwrap();
    assert_eq!(
        (c["title"].as_str(), c["state"].as_str(), c["body"].as_str()),
        (Some("Fix the sign-in flow"), Some("draft"), Some("details"))
    );
    let kinds: Vec<&str> = c["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["opened", "retitled", "edited", "draft"]);

    // Close, then the lists and totals.
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs/2/close",
            json!({ "reason": "not needed" }),
        )
        .await;
    assert_eq!(res.status(), 200);
    let list = |q: &'static str| {
        let anna = &anna;
        async move {
            anna.get(&format!("/api/v1/repos/anna/app/crs{q}"))
                .await
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let open_list = list("").await;
    assert_eq!(
        open_list["items"].as_array().unwrap().len(),
        1,
        "drafts count as open"
    );
    assert_eq!(
        open_list["totals"],
        json!({ "open": 1, "merged": 0, "closed": 1 })
    );
    let closed = list("?state=closed").await;
    assert_eq!(closed["items"][0]["number"], 2);
    let all = list("?state=all&sort=old").await;
    let numbers: Vec<i64> = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["number"].as_i64().unwrap())
        .collect();
    assert_eq!(numbers, [1, 2]);
    assert_eq!(
        list("?state=all&q=sign-in").await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        list("?state=all&author=anna").await["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        list("?state=all&author=nobody").await["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let page = list("?state=all&limit=1").await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    let next = page["next_cursor"].as_str().unwrap().to_owned();
    let rest: Value = anna
        .get(&format!(
            "/api/v1/repos/anna/app/crs?state=all&limit=1&cursor={next}"
        ))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(rest["items"].as_array().unwrap().len(), 1);
    assert!(rest["next_cursor"].is_null());

    // Closing twice, reopening, and reopening a pair someone opened again meanwhile.
    let res = anna
        .post("/api/v1/repos/anna/app/crs/2/close", json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(
        anna.post("/api/v1/repos/anna/app/crs/2/reopen", json!({}))
            .await
            .status(),
        200
    );
    anna.post("/api/v1/repos/anna/app/crs/2/close", json!({}))
        .await;
    assert_eq!(
        open(&anna, "second", "Tidy the docs, again").await.status(),
        201
    );
    let res = anna
        .post("/api/v1/repos/anna/app/crs/2/reopen", json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "change_request_exists");

    // Moving the base: to a branch that exists and has something to compare.
    work.run(&["push", "-q", "origin", "main~1:refs/heads/release"]);
    let res = anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/1",
            Some(json!({ "base": "release" })),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let c = cr(&anna, 1).await;
    assert_eq!(c["base"]["ref"], "release");
    assert!(
        c["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "base_changed")
    );
    // Its files now compare against the new base, as git does.
    work.run(&["fetch", "-q", "origin"]);
    let files: Value = anna
        .get("/api/v1/repos/anna/app/crs/1/files")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        lorx_view(&files),
        git_view(&work, "origin/release...origin/feature")
    );
    assert_eq!(
        c["merge_base"],
        work.run(&["merge-base", "origin/release", "origin/feature"])
    );
    // The event says where it went.
    let events = server.state.store.events_after(0, 1000).await.unwrap();
    let last = events
        .iter()
        .rev()
        .find(|e| e.kind == "change_request_updated")
        .unwrap();
    assert!(last.payload.contains("\"release\""), "{}", last.payload);
    // A closed request keeps its base.
    let res = anna
        .send(
            Method::PATCH,
            "/api/v1/repos/anna/app/crs/2",
            Some(json!({ "base": "release" })),
        )
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_may_see_and_change_change_requests() {
    let Fixture { server, anna, work } = fixture().await;
    branches(&work);
    assert_eq!(open(&anna, "feature", "The change").await.status(), 201);
    let bob = server.sign_up("bob").await;
    // A public repository's requests can be read by anyone signed in, and anonymously.
    assert_eq!(bob.get("/api/v1/repos/anna/app/crs/1").await.status(), 200);
    let anon = reqwest::get(server.url("/api/v1/repos/anna/app/crs/1"))
        .await
        .unwrap();
    assert_eq!(anon.status(), 200);
    let c = cr(&bob, 1).await;
    assert_eq!(c["viewer"]["can_edit"], false);
    // But not opened, edited or closed by someone who cannot write to it.
    assert_eq!(
        open(&bob, "feature", "mine").await.status(),
        StatusCode::FORBIDDEN
    );
    let res = bob
        .post("/api/v1/repos/anna/app/crs/1/close", json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    // A private repository's requests do not exist for him, like the repository.
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "secret", "visibility": "private", "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(
        anna.get("/api/v1/repos/anna/secret/crs").await.status(),
        200
    );
    assert_eq!(bob.get("/api/v1/repos/anna/secret/crs").await.status(), 404);
    assert_eq!(
        bob.get("/api/v1/repos/anna/secret/crs/1").await.status(),
        404
    );
    assert_eq!(
        anna.get("/api/v1/repos/anna/app/crs/99").await.status(),
        404
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reopened_request_catches_up_and_a_closed_draft_comes_back_a_draft() {
    let Fixture {
        server: _s,
        anna,
        work,
    } = fixture().await;
    branches(&work);
    let res = anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "Draft", "draft": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(
        anna.post("/api/v1/repos/anna/app/crs/1/close", json!({}))
            .await
            .status(),
        200
    );
    // Pushed while closed: not followed then.
    work.run(&["switch", "-q", "feature"]);
    write(&work, "while-closed.txt", b"x\n");
    let pushed = commit(&work, "while closed");
    work.run(&["push", "-q", "origin", "feature"]);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(cr(&anna, 1).await["revisions"].as_array().unwrap().len(), 1);
    // Reopened: a draft again, and up to date.
    let res = anna
        .post("/api/v1/repos/anna/app/crs/1/reopen", json!({}))
        .await;
    assert_eq!(res.status(), 200);
    let c: Value = res.json().await.unwrap();
    assert_eq!(c["state"], "draft");
    assert_eq!(c["head"]["sha"], pushed.as_str());
    assert_eq!(c["revisions"].as_array().unwrap().len(), 2);

    // Closed, then its head merged into the base: it cannot be reopened.
    anna.post("/api/v1/repos/anna/app/crs/1/close", json!({}))
        .await;
    work.run(&["switch", "-q", "main"]);
    work.run(&["merge", "-q", "--no-edit", "feature"]);
    work.run(&["push", "-q", "origin", "main"]);
    let res = anna
        .post("/api/v1/repos/anna/app/crs/1/reopen", json!({}))
        .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], "already_merged");
}
