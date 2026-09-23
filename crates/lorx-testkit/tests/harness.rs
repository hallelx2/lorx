//! HAL-1475: servers run side by side, mail is captured, and git runs isolated from the machine.

use lorx_server::mail::Email;
use lorx_testkit::{Git, TestServer, require_git};

#[tokio::test]
async fn servers_run_in_parallel_without_collisions() {
    let (a, b, c) = tokio::join!(
        TestServer::start(),
        TestServer::start(),
        TestServer::start()
    );
    let urls = [a.base_url(), b.base_url(), c.base_url()];
    assert_eq!(
        urls.iter().collect::<std::collections::HashSet<_>>().len(),
        3
    );
    for s in [&a, &b, &c] {
        let res = s.http().get(s.url("/api/v1/health")).send().await.unwrap();
        assert_eq!(res.status(), 200);
    }
    assert_ne!(a.scratch(), b.scratch());
}

#[tokio::test]
async fn mail_sent_by_the_server_can_be_read_back() {
    let server = TestServer::start().await;
    server
        .state
        .mailer
        .send(Email {
            to: "ada@lorx.invalid".into(),
            subject: "Your code".into(),
            text: "Code: 482913".into(),
            html: None,
        })
        .await
        .unwrap();
    let mail = server.mail.last_to("ada@lorx.invalid").expect("captured");
    assert!(mail.text.contains("482913"));
}

#[tokio::test]
async fn git_runs_with_a_fixed_identity() {
    require_git();
    let dir = tempfile::tempdir().unwrap();
    let git = Git::new(dir.path().join("w"));
    git.run(&["init", "-q", "-b", "main"]);
    std::fs::write(git.dir().join("a.txt"), "hi\n").unwrap();
    git.run(&["add", "."]);
    git.run(&["commit", "-q", "-m", "first"]);
    assert_eq!(
        git.run(&["log", "-1", "--format=%an <%ae>"]),
        "Lorx Test <test@lorx.invalid>"
    );
}

#[tokio::test]
async fn stopping_a_server_releases_it() {
    let server = TestServer::start().await;
    let url = server.url("/api/v1/health");
    server.stop().await;
    assert!(
        reqwest::get(url).await.is_err(),
        "nothing listens after stop"
    );
}
