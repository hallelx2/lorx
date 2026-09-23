//! HAL-1433: create, read, list, delete, restore and purge repositories, with permit() and
//! step-up. Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use lorx_testkit::{Git, TEST_PASSWORD, TestServer, WebClient, require_git};
use reqwest::StatusCode;
use serde_json::{Value, json};

async fn create(web: &WebClient, body: Value) -> reqwest::Response {
    web.post("/api/v1/repos", body).await
}

async fn error_code(res: reqwest::Response) -> (StatusCode, String) {
    let status = res.status();
    let body: Value = res.json().await.unwrap();
    (
        status,
        body["error"]["code"].as_str().unwrap_or("").to_owned(),
    )
}

async fn delete(web: &WebClient, path: &str, step_up: Option<&str>) -> reqwest::Response {
    let headers: Vec<(&str, String)> = step_up
        .map(|s| ("x-lorx-step-up", s.to_owned()))
        .into_iter()
        .collect();
    web.send_with(reqwest::Method::DELETE, path, None, &headers)
        .await
}

async fn step_up(web: &WebClient, password: &str) -> reqwest::Response {
    web.post("/api/v1/auth/step-up", json!({ "password": password }))
        .await
}

#[tokio::test]
async fn a_new_repository_can_be_pushed_to_at_once() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = create(
        &anna,
        json!({ "name": "hello", "visibility": "private", "description": "Say hi" }),
    )
    .await;
    assert_eq!(res.status(), 201);
    let repo: Value = res.json().await.unwrap();
    assert_eq!(repo["full_name"], "anna/hello");
    assert_eq!(repo["visibility"], "private");
    assert_eq!(repo["default_branch"], "main");
    assert_eq!(repo["empty"], true);
    assert_eq!(repo["viewer"]["can"], json!(["read", "push", "admin"]));
    assert!(
        repo["clone_urls"]["https"]
            .as_str()
            .unwrap()
            .ends_with("/anna/hello.git")
    );

    // The bare repository is in place and accepts a push.
    let bare = server.state.data.repo(repo["id"].as_str().unwrap());
    let work = Git::new(server.scratch().join("work"));
    work.run(&["init", "-q", "-b", "main"]);
    std::fs::write(work.dir().join("a.txt"), "hi\n").unwrap();
    work.run(&["add", "."]);
    work.run(&["commit", "-qm", "first"]);
    work.run(&["push", "-q", bare.to_str().unwrap(), "main"]);

    let repo: Value = anna
        .get("/api/v1/repos/anna/hello")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(repo["empty"], false);
    // No sample hooks or other template files came along.
    assert!(!bare.join("hooks").exists());
}

#[tokio::test]
async fn init_readme_starts_the_default_branch_with_a_readme() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = create(
        &anna,
        json!({ "name": "docs", "visibility": "public", "description": "The docs",
                                    "default_branch": "trunk", "init_readme": true }),
    )
    .await;
    assert_eq!(res.status(), 201);
    let repo: Value = res.json().await.unwrap();
    assert_eq!(repo["empty"], false);
    let bare = server.state.data.repo(repo["id"].as_str().unwrap());
    let clone = Git::new(server.scratch());
    clone.run(&["clone", "-q", bare.to_str().unwrap(), "docs"]);
    let readme = std::fs::read_to_string(server.scratch().join("docs/README.md")).unwrap();
    assert_eq!(readme, "# docs\n\nThe docs\n");
    let docs = Git::new(server.scratch().join("docs"));
    assert_eq!(docs.run(&["rev-parse", "--abbrev-ref", "HEAD"]), "trunk");
    let author = docs.run(&["log", "-1", "--format=%an <%ae>"]);
    assert!(author.starts_with("anna <anna@users.noreply."), "{author}");
}

#[tokio::test]
async fn names_are_unique_per_owner_and_validated() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    assert_eq!(
        create(&anna, json!({ "name": "hello", "visibility": "public" }))
            .await
            .status(),
        201
    );
    assert_eq!(
        error_code(create(&anna, json!({ "name": "HELLO", "visibility": "private" })).await).await,
        (StatusCode::CONFLICT, "conflict".into())
    );
    // Another owner may use the same name.
    assert_eq!(
        create(&tomi, json!({ "name": "hello", "visibility": "public" }))
            .await
            .status(),
        201
    );

    let long = "x".repeat(101);
    for bad in [
        ".",
        "..",
        "repo.git",
        "has space",
        "slash/name",
        "",
        long.as_str(),
    ] {
        let res = create(&anna, json!({ "name": bad, "visibility": "public" })).await;
        let (status, code) = error_code(res).await;
        assert_eq!(
            (status, code.as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed"),
            "{bad:?}"
        );
    }
    let res = create(
        &anna,
        json!({ "name": "ok", "visibility": "secret", "default_branch": "bad..name" }),
    )
    .await;
    let body: Value = res.json().await.unwrap();
    let fields = body["error"]["fields"].as_object().unwrap();
    assert!(
        fields.contains_key("visibility") && fields.contains_key("default_branch"),
        "{fields:?}"
    );
}

#[tokio::test]
async fn private_repositories_do_not_exist_for_anyone_else() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    create(&anna, json!({ "name": "secret", "visibility": "private" })).await;
    create(&anna, json!({ "name": "open", "visibility": "public" })).await;
    let anon = server.web();

    for who in [&tomi, &anon] {
        let (a, b) = (
            error_code(who.get("/api/v1/repos/anna/secret").await).await,
            error_code(who.get("/api/v1/repos/anna/nothing-here").await).await,
        );
        assert_eq!(a, (StatusCode::NOT_FOUND, "not_found".into()));
        assert_eq!(
            a, b,
            "a private repository looks exactly like a missing one"
        );
    }
    let open: Value = anon
        .get("/api/v1/repos/anna/open")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(open["viewer"]["can"], json!(["read"]));
    let open: Value = tomi
        .get("/api/v1/repos/ANNA/OPEN")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        open["full_name"], "anna/open",
        "addressing is case-insensitive"
    );

    let names = |v: Value| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let mine = names(
        anna.get("/api/v1/users/anna/repos")
            .await
            .json()
            .await
            .unwrap(),
    );
    assert_eq!(mine, ["open", "secret"]);
    for who in [&tomi, &anon] {
        let theirs = names(
            who.get("/api/v1/users/anna/repos")
                .await
                .json()
                .await
                .unwrap(),
        );
        assert_eq!(theirs, ["open"]);
    }
    assert_eq!(anon.get("/api/v1/users/ghost/repos").await.status(), 404);
}

#[tokio::test]
async fn nobody_creates_repositories_under_someone_else() {
    let server = TestServer::start().await;
    server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    let res = create(
        &tomi,
        json!({ "owner": "anna", "name": "x", "visibility": "public" }),
    )
    .await;
    assert_eq!(
        error_code(res).await,
        (StatusCode::FORBIDDEN, "forbidden".into())
    );
    // An email address is not an owner, so it cannot be used to probe for accounts.
    for owner in ["anna@lorx.test", "ghost"] {
        let res = create(
            &tomi,
            json!({ "owner": owner, "name": "x", "visibility": "public" }),
        )
        .await;
        assert_eq!(res.status(), 404, "{owner}");
    }
    let res = create(
        &server.web(),
        json!({ "name": "x", "visibility": "public" }),
    )
    .await;
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn deleting_needs_step_up_and_can_be_undone() {
    let server = TestServer::builder()
        .configure(|c| c.auth.step_up_grace_secs = 0)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let tomi = server.sign_up("tomi").await;
    create(&anna, json!({ "name": "hello", "visibility": "public" })).await;

    assert_eq!(
        error_code(delete(&anna, "/api/v1/repos/anna/hello", None).await).await,
        (StatusCode::FORBIDDEN, "step_up_required".into())
    );
    assert_eq!(
        error_code(step_up(&anna, "not my password").await).await,
        (StatusCode::UNAUTHORIZED, "invalid_credentials".into())
    );
    let res = step_up(&anna, TEST_PASSWORD).await;
    assert_eq!(res.status(), 200);
    let id = res.json::<Value>().await.unwrap()["step_up_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A step-up belongs to the session that made it.
    let other_session = server.web();
    other_session
        .post(
            "/api/v1/auth/signin",
            json!({ "username_or_email": "anna", "password": TEST_PASSWORD }),
        )
        .await;
    assert_eq!(
        delete(&other_session, "/api/v1/repos/anna/hello", Some(&id))
            .await
            .status(),
        403
    );
    // Someone who is not the owner never reaches the step-up question.
    assert_eq!(
        error_code(delete(&tomi, "/api/v1/repos/anna/hello", None).await).await,
        (StatusCode::FORBIDDEN, "forbidden".into())
    );

    assert_eq!(
        delete(&anna, "/api/v1/repos/anna/hello", Some(&id))
            .await
            .status(),
        204
    );
    assert_eq!(
        tomi.get("/api/v1/repos/anna/hello").await.status(),
        404,
        "gone for everyone else"
    );
    let mine: Value = anna
        .get("/api/v1/repos/anna/hello")
        .await
        .json()
        .await
        .unwrap();
    assert!(mine["deleted_at"].is_string() && mine["restorable_until"].is_string());
    assert_eq!(
        delete(&anna, "/api/v1/repos/anna/hello", Some(&id))
            .await
            .status(),
        409
    );
    // The name stays reserved while it can be restored.
    assert_eq!(
        create(&anna, json!({ "name": "hello", "visibility": "public" }))
            .await
            .status(),
        409
    );

    let res = anna
        .post("/api/v1/repos/anna/hello/restore", json!({}))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(tomi.get("/api/v1/repos/anna/hello").await.status(), 200);
}

#[tokio::test]
async fn a_fresh_sign_in_counts_as_step_up() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    create(&anna, json!({ "name": "hello", "visibility": "private" })).await;
    assert_eq!(
        delete(&anna, "/api/v1/repos/anna/hello", None)
            .await
            .status(),
        204
    );
}

#[tokio::test]
async fn purging_removes_the_row_and_the_git_data() {
    let server = TestServer::builder()
        .configure(|c| c.repos.restore_days = 0)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let repo: Value = create(&anna, json!({ "name": "hello", "visibility": "private" }))
        .await
        .json()
        .await
        .unwrap();
    let id = repo["id"].as_str().unwrap().to_owned();
    let bare = server.state.data.repo(&id);
    assert!(bare.exists());
    assert_eq!(
        delete(&anna, "/api/v1/repos/anna/hello", None)
            .await
            .status(),
        204
    );

    assert_eq!(
        lorx_server::repos::purge_due(&server.state).await.unwrap(),
        1
    );
    assert!(!bare.exists());
    assert!(server.state.store.repo_by_id(&id).await.unwrap().is_none());
    assert_eq!(anna.get("/api/v1/repos/anna/hello").await.status(), 404);
    // The name is free again.
    assert_eq!(
        create(&anna, json!({ "name": "hello", "visibility": "private" }))
            .await
            .status(),
        201
    );
    let events: Vec<String> = server
        .state
        .store
        .audit_for_user(repo["owner"]["id"].as_str().unwrap(), None, 20)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.action)
        .collect();
    for a in ["repo.create", "repo.delete", "repo.purge"] {
        assert!(events.iter().any(|e| e == a), "{a} in {events:?}");
    }
}
