//! HAL-1432: stock git and OpenSSH against the server's own SSH endpoint. Clone, fetch and
//! push with a registered key; who may do what; and everything that is not git is refused.
//! Runs on SQLite, and on Postgres when LORX_TEST_PG_URL is set.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use lorx_testkit::{TestServer, WebClient, require_git};
use reqwest::Method;
use serde_json::{Value, json};

async fn server() -> TestServer {
    TestServer::builder()
        .configure(|c| c.ssh.listen = Some("127.0.0.1:0".parse().unwrap()))
        .start()
        .await
}

fn port(server: &TestServer) -> u16 {
    server
        .state
        .ssh_addr
        .get()
        .expect("SSH is listening")
        .port()
}

/// A fresh key pair: (private key path, public key line).
fn keygen(dir: &Path, name: &str) -> (PathBuf, String) {
    let path = dir.join(name);
    assert!(
        Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", name, "-f"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let public = std::fs::read_to_string(path.with_extension("pub"))
        .unwrap()
        .trim()
        .to_owned();
    (path, public)
}

/// The ssh command git should use: only this key, no config, no agent, no host-key prompts.
fn ssh_command(key: &Path, port: u16) -> String {
    format!(
        "ssh -F /dev/null -i {} -p {port} -o IdentitiesOnly=yes -o IdentityAgent=none \
         -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
         -o LogLevel=ERROR",
        key.display()
    )
}

/// git in `dir` over SSH with `key`.
fn git(dir: &Path, key: &Path, port: u16, args: &[&str]) -> Output {
    std::fs::create_dir_all(dir).unwrap();
    Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", ssh_command(key, port))
        .env("GIT_AUTHOR_NAME", "Anna")
        .env("GIT_AUTHOR_EMAIL", "anna@lorx.test")
        .env("GIT_COMMITTER_NAME", "Anna")
        .env("GIT_COMMITTER_EMAIL", "anna@lorx.test")
        .args(args)
        .output()
        .unwrap()
}

fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn err(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// ssh itself, running `command` (or asking for a shell when empty). No local shell: the words
/// reach the server exactly as given, as one command line.
fn ssh(key: &Path, port: u16, user: &str, command: &[&str]) -> Output {
    let base = ssh_command(key, port);
    let mut words = base.split_whitespace();
    let mut cmd = Command::new(words.next().unwrap());
    cmd.args(words)
        .arg("-T")
        .arg(format!("{user}@127.0.0.1"))
        .args(command)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

async fn repo(web: &WebClient, name: &str, visibility: &str) {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": name, "visibility": visibility, "init_readme": true }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
}

async fn add_key(web: &WebClient, public: &str, usage: &str) -> String {
    let res = web
        .post(
            "/api/v1/user/keys",
            json!({ "key": public, "usage": usage, "name": usage }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn commit(dir: &Path, key: &Path, port: u16, file: &str) -> String {
    std::fs::write(dir.join(file), file).unwrap();
    ok(git(dir, key, port, &["add", "."]));
    ok(git(dir, key, port, &["commit", "-qm", file]));
    ok(git(dir, key, port, &["rev-parse", "HEAD"]))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clone_fetch_and_push_over_ssh_with_a_registered_key() {
    require_git();
    let server = server().await;
    let port = port(&server);
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "private").await;
    let keys = tempfile::tempdir().unwrap();
    let (key, public) = keygen(keys.path(), "anna");
    let key_id = add_key(&anna, &public, "auth").await;

    // The repository says where to clone from.
    let r: Value = anna
        .get("/api/v1/repos/anna/app")
        .await
        .json()
        .await
        .unwrap();
    let url = format!("ssh://git@127.0.0.1:{port}/anna/app.git");
    assert_eq!(r["clone_urls"]["ssh"], url);

    // Clone over protocol v2 and v0, push, fetch.
    let root = server.scratch().to_owned();
    for (dir, version) in [("v2", "2"), ("v0", "0")] {
        ok(git(
            &root,
            &key,
            port,
            &[
                "-c",
                &format!("protocol.version={version}"),
                "clone",
                "-q",
                &url,
                dir,
            ],
        ));
    }
    let work = root.join("v2");
    let head = commit(&work, &key, port, "over-ssh.txt");
    ok(git(&work, &key, port, &["push", "-q", "origin", "main"]));
    let other = root.join("v0");
    ok(git(&other, &key, port, &["fetch", "-q", "origin"]));
    assert_eq!(
        ok(git(&other, &key, port, &["rev-parse", "origin/main"])),
        head
    );

    // Recorded like any push: the history names anna as the pusher, the code API sees it.
    let history: Value = anna
        .get("/api/v1/repos/anna/app/refs/history?name=refs/heads/main")
        .await
        .json()
        .await
        .unwrap();
    let last = &history["items"][0];
    assert_eq!(last["after"], head.as_str(), "{history}");
    assert_eq!(last["pusher"], "anna", "{history}");
    let log: Value = anna
        .get("/api/v1/repos/anna/app/commits?ref=main")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(log["items"][0]["sha"], head.as_str());

    // A new branch, and its deletion.
    ok(git(
        &work,
        &key,
        port,
        &["push", "-q", "origin", "main:feature"],
    ));
    ok(git(
        &work,
        &key,
        port,
        &["push", "-q", "origin", ":feature"],
    ));

    // The key's last use is recorded.
    let listed: Value = anna.get("/api/v1/user/keys").await.json().await.unwrap();
    let used = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == key_id.as_str())
        .unwrap();
    assert!(used["last_used_at"].is_string(), "{listed}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_registered_auth_keys_get_in_and_access_is_checked_as_over_https() {
    require_git();
    let server = server().await;
    let port = port(&server);
    let anna = server.sign_up("anna").await;
    let bob = server.sign_up("bob").await;
    repo(&anna, "secret", "private").await;
    repo(&anna, "open", "public").await;
    let keys = tempfile::tempdir().unwrap();
    let (anna_key, anna_pub) = keygen(keys.path(), "anna");
    let (bob_key, bob_pub) = keygen(keys.path(), "bob");
    let (stranger, _) = keygen(keys.path(), "stranger");
    let (signing, signing_pub) = keygen(keys.path(), "signing");
    add_key(&anna, &anna_pub, "auth").await;
    add_key(&bob, &bob_pub, "both").await;
    add_key(&anna, &signing_pub, "signing").await;
    let root = server.scratch().to_owned();
    let url = |name: &str| format!("ssh://git@127.0.0.1:{port}/anna/{name}.git");

    // A key nobody registered, and a key registered for signing only: no way in.
    for key in [&stranger, &signing] {
        let out = git(&root, key, port, &["ls-remote", &url("open")]);
        assert!(!out.status.success());
        assert!(err(&out).contains("Permission denied"), "{}", err(&out));
    }
    // Only as `git@`.
    let out = ssh(
        &anna_key,
        port,
        "anna",
        &["git-upload-pack", "'anna/open.git'"],
    );
    assert!(!out.status.success());
    assert!(err(&out).contains("Permission denied"), "{}", err(&out));

    // bob: anna's private repository does not exist for him; her public one he can read but
    // not push to.
    let out = git(&root, &bob_key, port, &["ls-remote", &url("secret")]);
    assert!(!out.status.success());
    assert!(err(&out).contains("not found"), "{}", err(&out));
    let nope = git(&root, &bob_key, port, &["ls-remote", &url("nothing-here")]);
    assert_eq!(
        err(&out).replace("secret", "X"),
        err(&nope).replace("nothing-here", "X"),
        "a private repository answers exactly like a missing one"
    );
    ok(git(
        &root,
        &bob_key,
        port,
        &["clone", "-q", &url("open"), "bobs"],
    ));
    let bobs = root.join("bobs");
    commit(&bobs, &bob_key, port, "bob.txt");
    let out = git(&bobs, &bob_key, port, &["push", "-q", "origin", "main"]);
    assert!(!out.status.success());
    assert!(
        err(&out).contains("cannot push to anna/open"),
        "{}",
        err(&out)
    );

    // Removing the key shuts it out at once.
    let listed: Value = anna.get("/api/v1/user/keys").await.json().await.unwrap();
    for k in listed["items"].as_array().unwrap() {
        anna.send(
            Method::DELETE,
            &format!("/api/v1/user/keys/{}", k["id"].as_str().unwrap()),
            None,
        )
        .await;
    }
    let out = git(&root, &anna_key, port, &["ls-remote", &url("secret")]);
    assert!(!out.status.success());
    assert!(err(&out).contains("Permission denied"), "{}", err(&out));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shells_and_anything_that_is_not_git_are_refused() {
    require_git();
    let server = server().await;
    let port = port(&server);
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "public").await;
    let keys = tempfile::tempdir().unwrap();
    let (key, public) = keygen(keys.path(), "anna");
    add_key(&anna, &public, "auth").await;

    // A shell: a greeting that names the account, then goodbye.
    let out = ssh(&key, port, "git", &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        err(&out).contains("Hi anna!") && err(&out).contains("does not provide shell access"),
        "{}",
        err(&out)
    );
    // Commands that are not git, or git that is not a transport.
    for command in [
        &["ls", "-la"][..],
        &["sh", "-c", "'id'"],
        &["git-upload-pack", "'anna/app.git';", "id"],
        &["git-upload-archive", "'anna/app.git'"],
        &["git", "config", "--list"],
    ] {
        let out = ssh(&key, port, "git", command);
        assert!(!out.status.success(), "{command:?}");
        assert!(
            !String::from_utf8_lossy(&out.stdout).contains("uid="),
            "{command:?} ran something"
        );
    }
    let out = ssh(&key, port, "git", &["ls"]);
    assert!(
        err(&out).contains("Lorx only runs git here"),
        "{}",
        err(&out)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn branch_rules_hold_for_ssh_pushes_too() {
    require_git();
    let server = server().await;
    let port = port(&server);
    let anna = server.sign_up("anna").await;
    repo(&anna, "app", "private").await;
    let keys = tempfile::tempdir().unwrap();
    let (key, public) = keygen(keys.path(), "anna");
    add_key(&anna, &public, "auth").await;
    let res = anna
        .post(
            "/api/v1/repos/anna/app/rules",
            json!({ "pattern": "main", "block_force_push": true, "block_deletion": true }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    let root = server.scratch().to_owned();
    let url = format!("ssh://git@127.0.0.1:{port}/anna/app.git");
    ok(git(&root, &key, port, &["clone", "-q", &url, "w"]));
    let work = root.join("w");
    commit(&work, &key, port, "a.txt");
    ok(git(&work, &key, port, &["push", "-q", "origin", "main"]));
    // Rewrite history and force it: the rule refuses, over SSH as over HTTPS.
    ok(git(&work, &key, port, &["reset", "-q", "--hard", "HEAD~1"]));
    commit(&work, &key, port, "b.txt");
    let out = git(&work, &key, port, &["push", "-q", "-f", "origin", "main"]);
    assert!(!out.status.success());
    assert!(err(&out).to_lowercase().contains("force"), "{}", err(&out));
    let out = git(&work, &key, port, &["push", "-q", "origin", ":main"]);
    assert!(!out.status.success(), "deleting main is refused");
}
