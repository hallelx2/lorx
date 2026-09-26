//! HAL-1596: a repository's community files and its licence, for the About panel.

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

async fn repo_with_token(server: &TestServer, visibility: &str) -> (WebClient, Git) {
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": visibility }),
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
    let work = Git::new(server.scratch().join("app"));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + "/anna/app.git";
    work.run(&["remote", "add", "origin", &url]);
    (anna, work)
}

fn commit(work: &Git, files: &[(&str, &str)], message: &str) -> String {
    for (path, text) in files {
        let p = work.dir().join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", message]);
    work.push_main();
    work.run(&["rev-parse", "HEAD"])
}

trait PushMain {
    fn push_main(&self);
}

impl PushMain for Git {
    fn push_main(&self) {
        self.run(&["push", "-q", "origin", "main"]);
    }
}

async fn community(web: &WebClient, query: &str) -> (u16, Value) {
    let res = web
        .get(&format!("/api/v1/repos/anna/app/community{query}"))
        .await;
    let status = res.status().as_u16();
    (status, res.json().await.unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn community_files_are_found_where_github_looks_and_the_licence_is_named() {
    require_git();
    let server = TestServer::start().await;
    let (anna, work) = repo_with_token(&server, "public").await;

    // Nothing but code: nothing to show.
    let bare = commit(&work, &[("src/main.rs", "fn main() {}\n")], "code");
    let (status, c) = community(&anna, "").await;
    assert_eq!(status, 200);
    assert_eq!(
        c,
        json!({ "commit": bare, "readme": null, "license": null, "contributing": null, "code_of_conduct": null, "security": null })
    );

    // A root README and MIT licence, a contributing guide in .github/, a code of conduct and a
    // security policy in docs/. The root wins over .github/, which wins over docs/.
    let full = commit(
        &work,
        &[
            ("README.md", "# App\n"),
            (
                "LICENSE",
                "MIT License\n\nCopyright (c) 2026 Anna\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software...\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n",
            ),
            (".github/CONTRIBUTING.md", "Send a change request.\n"),
            ("docs/CONTRIBUTING.md", "Older guide.\n"),
            ("docs/CODE_OF_CONDUCT.md", "Be kind.\n"),
            ("docs/SECURITY.md", "Mail security@example.com.\n"),
        ],
        "community",
    );
    let (_, c) = community(&anna, "").await;
    assert_eq!(c["commit"], full);
    assert_eq!(c["readme"], json!({ "path": "README.md" }));
    assert_eq!(
        c["license"],
        json!({ "path": "LICENSE", "spdx_id": "MIT", "name": "MIT License" })
    );
    assert_eq!(
        c["contributing"],
        json!({ "path": ".github/CONTRIBUTING.md" })
    );
    assert_eq!(
        c["code_of_conduct"],
        json!({ "path": "docs/CODE_OF_CONDUCT.md" })
    );
    assert_eq!(c["security"], json!({ "path": "docs/SECURITY.md" }));

    // A licence we cannot name is still a licence.
    let other = commit(
        &work,
        &[("LICENSE", "Copyright Anna. All rights reserved.\n")],
        "own terms",
    );
    let (_, c) = community(&anna, "").await;
    assert_eq!(
        c["license"],
        json!({ "path": "LICENSE", "spdx_id": null, "name": "Other" })
    );

    // Any ref, and each commit's answer stays its own (it is cached per commit).
    let (_, c) = community(&anna, &format!("?ref={bare}")).await;
    assert_eq!(c["license"], Value::Null);
    let (_, c) = community(&anna, &format!("?ref={full}")).await;
    assert_eq!(c["license"]["spdx_id"], "MIT");
    let (_, c) = community(&anna, &format!("?ref={other}")).await;
    assert_eq!(c["license"]["name"], "Other");
    let (status, _) = community(&anna, "?ref=no-such-branch").await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_private_repository_s_files_are_its_readers_only() {
    require_git();
    let server = TestServer::start().await;
    let (anna, work) = repo_with_token(&server, "private").await;
    commit(
        &work,
        &[("LICENSE", "Apache License\nVersion 2.0, January 2004\n")],
        "licence",
    );
    let (status, c) = community(&anna, "").await;
    assert_eq!(status, 200);
    assert_eq!(c["license"]["spdx_id"], "Apache-2.0");

    let tomi = server.sign_up("tomi").await;
    let (status, _) = community(&tomi, "").await;
    assert_eq!(status, 404);
    let (status, _) = community(&server.web(), "").await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_empty_repository_says_so() {
    require_git();
    let server = TestServer::start().await;
    let (anna, _work) = repo_with_token(&server, "public").await;
    let (status, body) = community(&anna, "").await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "empty_repository");
}
