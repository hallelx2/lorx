//! A Lorx server against the mock GitHub, for the browser test of connecting GitHub
//! (apps/site/scripts/e2e-github.mjs). Prints one JSON line, then takes `suspend` and
//! `restore` on stdin, and stops when stdin closes.
//!
//!   cargo run -p lorx-testkit --example connect_github -- http://localhost:4052

use lorx_testkit::{
    APP_ID, INSTALLATION_ID, MockGitHubApp, TestServer, WEBHOOK_SECRET, github_user_id,
};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() {
    let site = std::env::args().nth(1).expect("the site's origin");
    let out = std::process::Command::new("openssl")
        .args(["genrsa", "2048"])
        .output()
        .expect("openssl genrsa");
    let key = String::from_utf8(out.stdout).expect("a PEM key");
    let app = MockGitHubApp::start().await;
    let (api, git) = (app.api_base(), app.git_base());
    let server = TestServer::builder()
        .configure(move |c| {
            c.web_url = Some(site);
            c.github_app = Some(lorx_server::config::GitHubAppConfig {
                app_id: APP_ID.into(),
                private_key: Some(key),
                private_key_file: None,
                webhook_secret: WEBHOOK_SECRET.into(),
                api_base: api,
                git_base: git,
                fast_retry: false,
            });
        })
        .start()
        .await;
    for name in [
        "storefront",
        "billing-api",
        "a-repository-with-quite-a-long-name-for-a-phone",
    ] {
        app.put_repo("acme", name, &[("README.md", "hi\n")]);
    }
    // One anna cannot administer, and one whose name she already uses here.
    app.set_repo_permission("anna", "acme/billing-api", "write");
    app.put_repo("acme", "taken-name", &[("README.md", "hi\n")]);
    let anna = server.sign_up("anna").await;
    anna.post(
        "/api/v1/repos",
        serde_json::json!({ "name": "taken-name", "visibility": "private" }),
    )
    .await;
    server.sign_up("bob").await;
    let store = &server.state.store;
    let user = store
        .user_by_username("anna")
        .await
        .expect("query")
        .expect("anna");
    store
        .link_identity(
            &user.id,
            "github",
            &lorx_db::ProviderProfile {
                provider_user_id: github_user_id("anna").to_string(),
                login: "anna".into(),
                name: "Anna".into(),
                verified_email: None,
            },
        )
        .await
        .expect("link");
    println!(
        "{}",
        serde_json::json!({ "api": server.url(""), "installation": INSTALLATION_ID })
    );
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        app.suspend(INSTALLATION_ID, line.trim() == "suspend");
        lorx_server::github_app::refresh_installation(&server.state, INSTALLATION_ID)
            .await
            .expect("refresh");
        println!("done");
    }
}
