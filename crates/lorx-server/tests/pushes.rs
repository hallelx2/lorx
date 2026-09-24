//! HAL-1491 and HAL-1434: what a push may do, what it did, and the events it produced. Stock
//! git against the real server, whose receive hooks run the built `lorx` binary. Runs on
//! SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::time::Duration;

use lorx_core::{Event, ZERO_OID};
use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

async fn repo(web: &WebClient, name: &str) -> Value {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json().await.unwrap()
}

async fn token(web: &WebClient) -> String {
    let res = web
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn remote(server: &TestServer, path: &str, secret: &str) -> String {
    server
        .base_url()
        .replacen("http://", &format!("http://x-token:{secret}@"), 1)
        + path
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn commit(work: &Git, file: &str, text: &str) -> String {
    std::fs::write(work.dir().join(file), text).unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", text]);
    work.run(&["rev-parse", "HEAD"])
}

/// A working copy of a new private repository `anna/<name>`, with `main` pushed.
struct Setup {
    server: TestServer,
    anna: WebClient,
    work: Git,
    repo_id: String,
}

async fn setup(server: TestServer, name: &str) -> Setup {
    let anna = server.sign_up("anna").await;
    let r = repo(&anna, name).await;
    let secret = token(&anna).await;
    let dir = server.scratch().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let work = Git::new(&dir);
    work.run(&["init", "-qb", "main"]);
    work.run(&[
        "remote",
        "add",
        "origin",
        &remote(&server, &format!("/anna/{name}.git"), &secret),
    ]);
    commit(&work, "a.txt", "first");
    work.run(&["push", "-q", "origin", "main"]);
    Setup {
        server,
        anna,
        work,
        repo_id: r["id"].as_str().unwrap().to_owned(),
    }
}

async fn ref_updates(web: &WebClient, name: &str) -> Vec<Value> {
    let res = web
        .get(&format!("/api/v1/repos/anna/{name}/refs/history?limit=100"))
        .await;
    assert_eq!(res.status(), 200);
    res.json::<Value>().await.unwrap()["items"]
        .as_array()
        .unwrap()
        .clone()
}

async fn rule(web: &WebClient, name: &str, body: Value) -> Value {
    let res = web
        .post(&format!("/api/v1/repos/anna/{name}/rules"), body)
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json().await.unwrap()
}

/// Every push event in the outbox, in order.
async fn push_events(server: &TestServer) -> Vec<(String, String, String, bool)> {
    server
        .state
        .store
        .events_after(0, 1000)
        .await
        .unwrap()
        .into_iter()
        .filter_map(
            |e| match serde_json::from_str::<Event>(&e.payload).unwrap() {
                Event::Push {
                    r#ref,
                    before,
                    after,
                    forced,
                    ..
                } => Some((r#ref, before, after, forced)),
                _ => None,
            },
        )
        .collect()
}

fn server_git(server: &TestServer, repo_id: &str) -> Git {
    Git::new(server.state.data.repo(repo_id))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_ref_update_is_recorded_once_with_one_event() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    let first = s.work.run(&["rev-parse", "HEAD"]);

    // create a branch, fast-forward main, delete the branch: three pushes, three refs
    s.work.run(&["switch", "-qc", "feature"]);
    let f = commit(&s.work, "f.txt", "feature");
    s.work.run(&["push", "-q", "origin", "feature"]);
    s.work.run(&["switch", "-q", "main"]);
    let second = commit(&s.work, "b.txt", "second");
    s.work.run(&["push", "-q", "origin", "main"]);
    s.work.run(&["push", "-q", "origin", "--delete", "feature"]);

    let rows = ref_updates(&s.anna, "app").await;
    let seen: Vec<(String, String, String, String)> = rows
        .iter()
        .rev()
        .map(|r| {
            (
                r["ref"].as_str().unwrap().to_owned(),
                r["before"].as_str().unwrap().to_owned(),
                r["after"].as_str().unwrap().to_owned(),
                r["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let want = vec![
        (
            "refs/heads/main".to_owned(),
            ZERO_OID.to_owned(),
            first.clone(),
            "applied".to_owned(),
        ),
        (
            "refs/heads/feature".to_owned(),
            ZERO_OID.to_owned(),
            f.clone(),
            "applied".to_owned(),
        ),
        (
            "refs/heads/main".to_owned(),
            first.clone(),
            second.clone(),
            "applied".to_owned(),
        ),
        (
            "refs/heads/feature".to_owned(),
            f.clone(),
            ZERO_OID.to_owned(),
            "applied".to_owned(),
        ),
    ];
    assert_eq!(seen, want);
    assert!(
        rows.iter()
            .all(|r| r["pusher"] == "anna" && r["forced"] == false)
    );
    // The deleted branch's head is kept, and the API says where.
    let deleted = &rows[0];
    let history = deleted["history_ref"].as_str().unwrap();
    assert!(history.starts_with("refs/lorx/history/"));
    assert_eq!(
        server_git(&s.server, &s.repo_id).run(&["rev-parse", history]),
        f
    );

    // One ref's history, by branch name or full name.
    for name in ["feature", "refs/heads/feature"] {
        let res = s
            .anna
            .get(&format!("/api/v1/repos/anna/app/refs/history?name={name}"))
            .await;
        let items: Value = res.json().await.unwrap();
        assert_eq!(items["items"].as_array().unwrap().len(), 2, "{name}");
    }

    let events = push_events(&s.server).await;
    assert_eq!(
        events,
        want.into_iter()
            .map(|(r, b, a, _)| (r, b, a, false))
            .collect::<Vec<_>>(),
        "one event per applied ref update, in order"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_force_push_to_a_protected_branch_is_refused_and_leaves_nothing_behind() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    rule(
        &s.anna,
        "app",
        json!({ "pattern": "main", "block_force_push": true }),
    )
    .await;
    let before = s.work.run(&["rev-parse", "HEAD"]);

    // rewrite main
    s.work.run(&["commit", "-q", "--amend", "-m", "rewritten"]);
    let rewritten = s.work.run(&["rev-parse", "HEAD"]);
    let out = s.work.output(&["push", "-f", "origin", "main"]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("remote: refs/heads/main: main is protected: force-pushes are not allowed"),
        "{err}"
    );
    assert!(err.contains("pre-receive hook declined"), "{err}");

    // The server's main did not move, and the rewritten commit never reached the repository.
    let server = server_git(&s.server, &s.repo_id);
    assert_eq!(server.run(&["rev-parse", "refs/heads/main"]), before);
    assert!(
        !server
            .output(&["cat-file", "-e", &rewritten])
            .status
            .success(),
        "quarantined objects were kept"
    );
    // Nothing recorded, no event.
    assert_eq!(ref_updates(&s.anna, "app").await.len(), 1);
    assert_eq!(push_events(&s.server).await.len(), 1);

    // A fast-forward is still fine.
    s.work.run(&["reset", "-q", "--hard", &before]);
    commit(&s.work, "c.txt", "forward");
    let ok = s.work.output(&["push", "-q", "origin", "main"]);
    assert!(ok.status.success(), "{}", stderr(&ok));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unprotected_force_push_is_kept_in_history() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    s.work.run(&["switch", "-qc", "wip"]);
    let old = commit(&s.work, "w.txt", "wip");
    s.work.run(&["push", "-q", "origin", "wip"]);
    s.work
        .run(&["commit", "-q", "--amend", "-m", "wip, amended"]);
    let new = s.work.run(&["rev-parse", "HEAD"]);
    let out = s.work.output(&["push", "-qf", "origin", "wip"]);
    assert!(out.status.success(), "{}", stderr(&out));

    let latest = &ref_updates(&s.anna, "app").await[0];
    assert_eq!(latest["ref"], "refs/heads/wip");
    assert_eq!(latest["before"], old);
    assert_eq!(latest["after"], new);
    assert_eq!(latest["forced"], true);
    let history = latest["history_ref"].as_str().unwrap();
    assert_eq!(
        server_git(&s.server, &s.repo_id).run(&["rev-parse", history]),
        old
    );
    assert!(
        push_events(&s.server).await.last().unwrap().3,
        "the event says forced"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deletion_and_direct_pushes_follow_the_rules() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    // The default branch can never be deleted.
    let out = s.work.output(&["push", "origin", "--delete", "main"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("main is the default branch and cannot be deleted"),
        "{}",
        stderr(&out)
    );

    rule(
        &s.anna,
        "app",
        json!({ "pattern": "release/*", "block_deletion": true, "require_change_request": true }),
    )
    .await;
    // Creating a protected branch is allowed.
    s.work.run(&["switch", "-qc", "release/1"]);
    let out = s.work.output(&["push", "-q", "origin", "release/1"]);
    assert!(out.status.success(), "{}", stderr(&out));
    // Updating it directly is not.
    commit(&s.work, "r.txt", "straight to release");
    let out = s.work.output(&["push", "origin", "release/1"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains(
            "release/1 is protected by the rule release/*: it changes only through a change request"
        ),
        "{}",
        stderr(&out)
    );
    // Nor is deleting it.
    let out = s.work.output(&["push", "origin", "--delete", "release/1"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("it cannot be deleted"),
        "{}",
        stderr(&out)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_push_is_accepted_whole_or_not_at_all() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    rule(
        &s.anna,
        "app",
        json!({ "pattern": "main", "block_force_push": true }),
    )
    .await;
    s.work.run(&["switch", "-qc", "ok-branch"]);
    commit(&s.work, "o.txt", "fine on its own");
    s.work.run(&["switch", "-q", "main"]);
    s.work.run(&["commit", "-q", "--amend", "-m", "rewritten"]);
    let out = s
        .work
        .output(&["push", "-f", "origin", "main", "ok-branch"]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("Nothing was pushed: a push is accepted whole or not at all."),
        "{err}"
    );
    let server = server_git(&s.server, &s.repo_id);
    assert!(
        !server
            .output(&["rev-parse", "--verify", "-q", "refs/heads/ok-branch"])
            .status
            .success()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reserved_and_unknown_refs_are_refused() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    for target in ["refs/lorx/history/mine", "refs/pull/1/head"] {
        let out = s
            .work
            .output(&["push", "origin", &format!("HEAD:{target}")]);
        assert!(!out.status.success(), "{target} was accepted");
    }
    let out = s
        .work
        .output(&["push", "origin", "HEAD:refs/lorx/history/mine"]);
    assert!(
        stderr(&out).contains("refs/lorx/ is kept by Lorx"),
        "{}",
        stderr(&out)
    );
    // Tags are fine.
    let out = s
        .work
        .output(&["push", "-q", "origin", "HEAD:refs/tags/v1"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// Sends one hook message over the server's socket, as `lorx hook` does.
async fn hook_call(server: &TestServer, msg: Value) -> Value {
    let socket = server.state.hooks.socket.clone();
    tokio::task::spawn_blocking(move || {
        use std::io::{BufRead, BufReader, Write};
        let mut c = std::os::unix::net::UnixStream::connect(socket).unwrap();
        c.write_all(format!("{msg}\n").as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(c).read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_revoked_while_the_objects_upload_stops_the_push() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    // A push in progress with anna's token, as the git handler registers it...
    let list: Value = s
        .anna
        .get("/api/v1/user/tokens")
        .await
        .json()
        .await
        .unwrap();
    let token_id = list["items"][0]["id"].as_str().unwrap().to_owned();
    let user = s
        .server
        .state
        .store
        .user_by_username("anna")
        .await
        .unwrap()
        .unwrap();
    let token = s
        .server
        .state
        .store
        .token_of(&user.id, &token_id)
        .await
        .unwrap()
        .unwrap();
    let repo = s
        .server
        .state
        .store
        .repo_by_id(&s.repo_id)
        .await
        .unwrap()
        .unwrap();
    let reg = s
        .server
        .state
        .hooks
        .register(repo, lorx_server::authz::Principal::Token { user, token });
    // ...then the token is revoked before pre-receive runs.
    let res = s
        .anna
        .send(
            Method::DELETE,
            &format!("/api/v1/user/tokens/{token_id}"),
            None,
        )
        .await;
    assert_eq!(res.status(), 204);
    let main = s.work.run(&["rev-parse", "HEAD"]);
    let reply = hook_call(
        &s.server,
        json!({ "protocol": lorx_server::hooks::PROTOCOL, "token": reg.token, "hook": "pre-receive",
                "updates": [{ "old": ZERO_OID, "new": main, "ref": "refs/heads/late" }] }),
    )
    .await;
    assert_eq!(reply["ok"], false);
    assert_eq!(
        reply["messages"][0],
        "Your access token was revoked during the push."
    );
    // Each hook runs once per push.
    let again = hook_call(
        &s.server,
        json!({ "protocol": lorx_server::hooks::PROTOCOL, "token": reg.token, "hook": "pre-receive", "updates": [] }),
    )
    .await;
    assert_eq!(again["messages"][0], "This hook already ran for this push.");
    // Once the request ends, the token is forgotten.
    let t = reg.token.clone();
    drop(reg);
    let gone = hook_call(
        &s.server,
        json!({ "protocol": lorx_server::hooks::PROTOCOL, "token": t, "hook": "post-receive", "updates": [] }),
    )
    .await;
    assert_eq!(gone["ok"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn events_survive_a_restart_and_are_delivered_at_least_once() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    commit(&s.work, "b.txt", "second");
    s.work.run(&["push", "-q", "origin", "main"]);
    let server = s.server.restart().await;

    // A consumer that has never run gets both, in order.
    let mut sub = server.state.events.subscribe("test").await.unwrap();
    let a = tokio::time::timeout(Duration::from_secs(5), sub.next())
        .await
        .unwrap()
        .unwrap();
    let b = tokio::time::timeout(Duration::from_secs(5), sub.next())
        .await
        .unwrap()
        .unwrap();
    assert!(a.seq < b.seq);
    assert!(matches!(&a.event, Event::Push { before, .. } if before == ZERO_OID));
    assert!(matches!(&b.event, Event::Push { pusher: Some(p), .. } if p == "anna"));
    // Only the first is acknowledged: the second comes again after a restart.
    sub.ack(a.seq).await.unwrap();
    drop(sub);
    let server = server.restart().await;
    let mut sub = server.state.events.subscribe("test").await.unwrap();
    let again = tokio::time::timeout(Duration::from_secs(5), sub.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.seq, b.seq);
    sub.ack(again.seq).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(500), sub.next())
            .await
            .is_err(),
        "nothing left after acknowledging"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_subscriber_is_woken_by_a_push() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    let mut sub = s.server.state.events.subscribe("live").await.unwrap();
    let first = sub.next().await.unwrap();
    sub.ack(first.seq).await.unwrap();
    let waiting = tokio::spawn(async move { sub.next().await.unwrap() });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let head = commit(&s.work, "b.txt", "live");
    s.work.run(&["push", "-q", "origin", "main"]);
    let got = tokio::time::timeout(Duration::from_secs(1), waiting)
        .await
        .expect("woken promptly")
        .unwrap();
    assert!(matches!(got.event, Event::Push { after, .. } if after == head));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn updates_a_push_never_reported_are_settled_at_startup() {
    require_git();
    // Settled once older than the longest push (5 s here) plus the grace (none here).
    let server = TestServer::builder()
        .configure(|c| {
            c.git.max_duration_secs = 5;
            c.git.settle_grace_secs = 0;
        })
        .start()
        .await;
    let s = setup(server, "app").await;
    let main = s.work.run(&["rev-parse", "HEAD"]);
    // As if the server stopped between git moving a ref and post-receive reporting it: a
    // pending row for an update that did happen, and one for an update that did not.
    let server = server_git(&s.server, &s.repo_id);
    server.run(&["update-ref", "refs/heads/done", &main]);
    s.server
        .state
        .store
        .record_pending_push(
            "01JPENDINGPUSH00000000000",
            &s.repo_id,
            None,
            None,
            &[
                lorx_db::NewRefUpdate {
                    ref_name: "refs/heads/done",
                    before: ZERO_OID,
                    after: &main,
                    forced: false,
                },
                lorx_db::NewRefUpdate {
                    ref_name: "refs/heads/never",
                    before: ZERO_OID,
                    after: &main,
                    forced: false,
                },
            ],
        )
        .await
        .unwrap();
    let repo_id = s.repo_id.clone();
    // Too young to settle yet: a push could still be running.
    let pending = s
        .server
        .state
        .store
        .pending_ref_updates(None, None)
        .await
        .unwrap();
    assert_eq!(pending.len(), 2);
    tokio::time::sleep(Duration::from_secs(6)).await;
    let server = s.server.restart().await;
    // The sweep runs at start; give it a moment.
    for _ in 0..50 {
        if server
            .state
            .store
            .pending_ref_updates(None, None)
            .await
            .unwrap()
            .is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let rows = server
        .state
        .store
        .ref_updates_of_repo(&repo_id, None, None, 100)
        .await
        .unwrap();
    let status = |r: &str| {
        rows.iter()
            .find(|x| x.ref_name == r)
            .map(|x| x.status.as_str())
    };
    assert_eq!(status("refs/heads/done"), Some("applied"));
    assert_eq!(status("refs/heads/never"), Some("failed"));
    let events = push_events(&server).await;
    assert_eq!(
        events.iter().filter(|e| e.0 == "refs/heads/done").count(),
        1
    );
    assert_eq!(
        events.iter().filter(|e| e.0 == "refs/heads/never").count(),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn branch_rules_need_admin_and_step_up_and_are_audited() {
    require_git();
    let server = TestServer::builder()
        .configure(|c| c.auth.step_up_grace_secs = 0)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let r = repo(&anna, "app").await;
    let path = "/api/v1/repos/anna/app/rules";

    // no step-up
    let res = anna
        .post(path, json!({ "pattern": "main", "block_force_push": true }))
        .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "step_up_required"
    );
    let su: Value = anna
        .post(
            "/api/v1/auth/step-up",
            json!({ "password": lorx_testkit::TEST_PASSWORD }),
        )
        .await
        .json()
        .await
        .unwrap();
    let header = [(
        "x-lorx-step-up",
        su["step_up_id"].as_str().unwrap().to_owned(),
    )];

    // a bad pattern
    let res = anna
        .post_with(path, json!({ "pattern": "refs/heads/main" }), &header)
        .await;
    assert_eq!(res.status(), 422);
    // created, then a duplicate refused
    let res = anna
        .post_with(
            path,
            json!({ "pattern": "main", "block_force_push": true }),
            &header,
        )
        .await;
    assert_eq!(res.status(), 201);
    let created: Value = res.json().await.unwrap();
    let res = anna
        .post_with(path, json!({ "pattern": "main" }), &header)
        .await;
    assert_eq!(res.status(), 409);
    // changed, then listed
    let id = created["id"].as_str().unwrap();
    let res = anna
        .send_with(
            Method::PATCH,
            &format!("{path}/{id}"),
            Some(json!({ "block_force_push": false, "block_deletion": true })),
            &header,
        )
        .await;
    assert_eq!(res.status(), 200);
    let list: Value = anna.get(path).await.json().await.unwrap();
    assert_eq!(list["items"][0]["block_force_push"], false);
    assert_eq!(list["items"][0]["block_deletion"], true);
    // A field left out keeps its value.
    let res = anna
        .send_with(
            Method::PATCH,
            &format!("{path}/{id}"),
            Some(json!({ "require_change_request": true })),
            &header,
        )
        .await;
    let patched: Value = res.json().await.unwrap();
    assert_eq!(patched["block_deletion"], true);
    assert_eq!(patched["require_change_request"], true);

    // someone else: the repository does not exist for them
    let bob = server.sign_up("bob").await;
    assert_eq!(bob.get(path).await.status(), 404);
    assert_eq!(
        bob.get("/api/v1/repos/anna/app/refs/history")
            .await
            .status(),
        404
    );

    // removed
    let res = anna
        .send_with(Method::DELETE, &format!("{path}/{id}"), None, &header)
        .await;
    assert_eq!(res.status(), 204);
    let res = anna
        .send_with(Method::DELETE, &format!("{path}/{id}"), None, &header)
        .await;
    assert_eq!(res.status(), 404);

    let actions: Vec<String> = server
        .state
        .store
        .audit_for_user(r["owner"]["id"].as_str().unwrap(), None, 50)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    for a in [
        "repo.branch_rule.create",
        "repo.branch_rule.update",
        "repo.branch_rule.delete",
    ] {
        assert!(actions.iter().any(|x| x == a), "{a} in {actions:?}");
    }
}

#[tokio::test]
async fn the_hook_socket_ignores_unknown_pushes_and_the_hook_needs_lorx() {
    require_git();
    let server = TestServer::start().await;
    // A made-up token is refused.
    let reply = hook_call(
        &server,
        json!({ "protocol": lorx_server::hooks::PROTOCOL, "token": "nope", "hook": "pre-receive", "updates": [] }),
    )
    .await;
    assert_eq!(reply["ok"], false);

    // The hook run outside a Lorx push refuses.
    let out = std::process::Command::new(lorx_testkit::hook_program())
        .args(["hook", "pre-receive"])
        .env_remove("LORX_HOOK_SOCKET")
        .env_remove("LORX_HOOK_TOKEN")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(stderr(&out).contains("accepts pushes only through Lorx"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_protected_branch_cannot_be_deleted_and_pushed_again() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    s.work
        .run(&["push", "-q", "origin", "HEAD:refs/heads/release/1"]);
    // Only force-pushes are blocked; deletion is refused too, or the rule is meaningless.
    rule(
        &s.anna,
        "app",
        json!({ "pattern": "release/*", "block_force_push": true }),
    )
    .await;
    let out = s.work.output(&["push", "origin", "--delete", "release/1"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("it cannot be deleted"),
        "{}",
        stderr(&out)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_refs_are_never_advertised_or_fetchable() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    s.work.run(&["switch", "-qc", "gone"]);
    commit(&s.work, "g.txt", "soon deleted");
    s.work.run(&["push", "-q", "origin", "gone"]);
    s.work.run(&["push", "-q", "origin", "--delete", "gone"]);
    let latest = &ref_updates(&s.anna, "app").await[0];
    let history = latest["history_ref"].as_str().unwrap().to_owned();
    // Kept on the server...
    assert!(
        server_git(&s.server, &s.repo_id)
            .output(&["rev-parse", "--verify", &history])
            .status
            .success()
    );
    // ...but not part of the repository as git clients see it.
    let listed = s.work.run(&["ls-remote", "origin"]);
    assert!(!listed.contains("refs/lorx/"), "{listed}");
    let out = s.work.output(&["fetch", "origin", &history]);
    assert!(!out.status.success(), "a history ref was fetchable");
    // A mirror clone pushed back is not blocked by refs it never saw (it would otherwise try
    // to delete them).
    let url = s.work.run(&["remote", "get-url", "origin"]);
    let scratch = Git::new(s.server.scratch());
    scratch.run(&["clone", "-q", "--mirror", &url, "mirror.git"]);
    let mirror = Git::new(s.server.scratch().join("mirror.git"));
    let out = mirror.output(&["push", "--mirror", "origin"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fast_forward_of_notes_is_not_forced() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    s.work.run(&["notes", "add", "-m", "one", "HEAD"]);
    s.work.run(&["push", "-q", "origin", "refs/notes/commits"]);
    commit(&s.work, "n.txt", "more");
    s.work.run(&["notes", "add", "-m", "two", "HEAD"]);
    s.work.run(&["push", "-q", "origin", "refs/notes/commits"]);
    let latest = &ref_updates(&s.anna, "app").await[0];
    assert_eq!(latest["ref"], "refs/notes/commits");
    assert_eq!(latest["forced"], false);
    assert!(latest["history_ref"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pushes_are_refused_while_the_hooks_are_missing() {
    require_git();
    let s = setup(TestServer::start().await, "app").await;
    std::fs::remove_file(s.server.state.hooks.dir.join("pre-receive")).unwrap();
    commit(&s.work, "m.txt", "unchecked?");
    let out = s.work.output(&["push", "origin", "main"]);
    assert!(
        !out.status.success(),
        "a push went through without its checks"
    );
    assert!(
        stderr(&out).contains("503") || stderr(&out).contains("unavailable"),
        "{}",
        stderr(&out)
    );
}

#[tokio::test]
async fn a_server_whose_hooks_git_would_not_run_does_not_start() {
    require_git();
    let dir = tempfile::tempdir().unwrap();
    let config = lorx_server::Config {
        data_dir: dir.path().join("data"),
        git: lorx_server::config::GitConfig {
            // Not lorx: git runs it, it accepts everything.
            hook_program: Some("/bin/true".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let err = match lorx_server::build(config, lorx_server::BuildOptions::default()).await {
        Ok(_) => panic!("the server started with hooks that check nothing"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains("git does not run Lorx's receive hooks"),
        "{err}"
    );
}

#[tokio::test]
async fn an_event_cursor_never_moves_backwards() {
    let server = TestServer::start().await;
    let store = &server.state.store;
    store.advance_event_cursor("c", 10).await.unwrap();
    store.advance_event_cursor("c", 4).await.unwrap();
    assert_eq!(store.event_cursor("c").await.unwrap(), 10);
    store.advance_event_cursor("c", 12).await.unwrap();
    assert_eq!(store.event_cursor("c").await.unwrap(), 12);
}
