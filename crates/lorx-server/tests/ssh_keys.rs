//! HAL-1485: SSH keys on accounts, and the "Verified" badge on commits and tags.
//!
//! Keys come from ssh-keygen and signatures from git itself (`gpg.format=ssh`), pushed over
//! HTTPS; git's own `verify-commit` is the reference for which signatures are sound.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

/// A fresh key pair: (private key path, public key line).
fn keygen(dir: &Path, name: &str, kind: &str, bits: Option<u32>) -> (PathBuf, String) {
    let path = dir.join(name);
    let mut cmd = Command::new("ssh-keygen");
    cmd.args(["-q", "-t", kind, "-N", "", "-C", name, "-f"])
        .arg(&path);
    if let Some(b) = bits {
        cmd.args(["-b", &b.to_string()]);
    }
    assert!(cmd.status().unwrap().success());
    let public = std::fs::read_to_string(path.with_extension("pub"))
        .unwrap()
        .trim()
        .to_owned();
    (path, public)
}

/// `SHA256:…` as ssh-keygen prints it.
fn fingerprint(public: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("k.pub");
    std::fs::write(&f, public).unwrap();
    let out = Command::new("ssh-keygen")
        .arg("-lf")
        .arg(&f)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned()
}

async fn add_key(web: &WebClient, key: &str, usage: &str, name: &str) -> reqwest::Response {
    web.post(
        "/api/v1/user/keys",
        json!({ "key": key, "usage": usage, "name": name }),
    )
    .await
}

async fn keys(web: &WebClient) -> Vec<Value> {
    let res = web.get("/api/v1/user/keys").await;
    assert_eq!(res.status(), 200);
    res.json::<Value>().await.unwrap()["items"]
        .as_array()
        .unwrap()
        .clone()
}

async fn code(res: reqwest::Response) -> (StatusCode, String, Value) {
    let status = res.status();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    (
        status,
        body["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        body,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keys_are_added_listed_changed_and_removed_and_private_keys_never_stored() {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let bob = server.sign_up("bob").await;
    let dir = tempfile::tempdir().unwrap();
    let (private_path, public) = keygen(dir.path(), "laptop", "ed25519", None);
    let private = std::fs::read_to_string(&private_path).unwrap();

    // A private key: refused with its own code, and nothing is kept.
    let (status, err, body) = code(add_key(&anna, &private, "both", "oops").await).await;
    assert_eq!(
        (status, err.as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "private_key")
    );
    assert!(
        !body.to_string().contains("OPENSSH PRIVATE KEY"),
        "the key is not echoed back"
    );
    assert!(keys(&anna).await.is_empty());

    // A public key, named after its comment when no name is given.
    let res = add_key(&anna, &public, "auth", "").await;
    assert_eq!(res.status(), 201);
    let added: Value = res.json().await.unwrap();
    assert_eq!(added["name"], "laptop");
    assert_eq!(added["usage"], "auth");
    assert_eq!(added["algorithm"], "ssh-ed25519");
    assert_eq!(added["fingerprint"], fingerprint(&public));
    assert!(
        !added["public_key"].as_str().unwrap().contains("laptop"),
        "no comment kept"
    );
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(keys(&anna).await.len(), 1);

    // Its owner is told.
    let mail = server
        .mail
        .wait_for("anna@lorx.test", std::time::Duration::from_secs(5), |m| {
            m.subject.contains("SSH key was added")
        })
        .await
        .expect("key-added email");
    assert!(mail.text.contains(&fingerprint(&public)));

    // One account per key.
    let (status, err, _) = code(add_key(&anna, &public, "signing", "again").await).await;
    assert_eq!((status, err.as_str()), (StatusCode::CONFLICT, "key_exists"));
    let (status, err, _) = code(add_key(&bob, &public, "auth", "mine").await).await;
    assert_eq!((status, err.as_str()), (StatusCode::CONFLICT, "key_in_use"));

    // Weak and malformed keys are refused, with the reason on the field.
    let (_, rsa2048) = keygen(dir.path(), "old", "rsa", Some(2048));
    let (status, _, body) = code(add_key(&anna, &rsa2048, "auth", "old").await).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["error"]["fields"]["key"]
            .as_str()
            .unwrap()
            .contains("3072")
    );
    let (status, _, _) = code(add_key(&anna, "ssh-ed25519 nonsense", "auth", "x").await).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Renamed and widened.
    let res = anna
        .send(
            Method::PATCH,
            &format!("/api/v1/user/keys/{id}"),
            Some(json!({ "name": "work laptop", "usage": "both" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let changed: Value = res.json().await.unwrap();
    assert_eq!(
        (changed["name"].as_str(), changed["usage"].as_str()),
        (Some("work laptop"), Some("both"))
    );

    // Nobody else can touch it.
    let res = bob
        .send(Method::DELETE, &format!("/api/v1/user/keys/{id}"), None)
        .await;
    assert_eq!(res.status(), 404);
    let res = anna
        .send(Method::DELETE, &format!("/api/v1/user/keys/{id}"), None)
        .await;
    assert_eq!(res.status(), 204);
    assert!(keys(&anna).await.is_empty());
    let res = anna
        .send(Method::DELETE, &format!("/api/v1/user/keys/{id}"), None)
        .await;
    assert_eq!(res.status(), 404);
    // Free again: bob can add it now.
    assert_eq!(add_key(&bob, &public, "auth", "mine").await.status(), 201);
}

#[tokio::test]
async fn adding_a_key_needs_step_up_and_a_session() {
    let server = TestServer::builder()
        .configure(|c| c.auth.step_up_grace_secs = 0)
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    let dir = tempfile::tempdir().unwrap();
    let (_, public) = keygen(dir.path(), "k", "ed25519", None);
    let (status, err, _) = code(add_key(&anna, &public, "auth", "k").await).await;
    assert_eq!(
        (status, err.as_str()),
        (StatusCode::FORBIDDEN, "step_up_required")
    );
    let step: Value = anna
        .post(
            "/api/v1/auth/step-up",
            json!({ "password": lorx_testkit::TEST_PASSWORD }),
        )
        .await
        .json()
        .await
        .unwrap();
    let res = anna
        .post_with(
            "/api/v1/user/keys",
            json!({ "key": public, "usage": "signing", "name": "k" }),
            &[(
                "x-lorx-step-up",
                step["step_up_id"].as_str().unwrap().to_owned(),
            )],
        )
        .await;
    assert_eq!(res.status(), 201);
    // Widening a signing key to git over SSH is a new way to push: step-up again.
    let id = res.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = anna
        .send(
            Method::PATCH,
            &format!("/api/v1/user/keys/{id}"),
            Some(json!({ "usage": "both" })),
        )
        .await;
    assert_eq!(code(res).await.1, "step_up_required");
    // With step-up it is allowed, and the owner is told: the key can now push.
    let step: Value = anna
        .post(
            "/api/v1/auth/step-up",
            json!({ "password": lorx_testkit::TEST_PASSWORD }),
        )
        .await
        .json()
        .await
        .unwrap();
    let res = anna
        .send_with(
            Method::PATCH,
            &format!("/api/v1/user/keys/{id}"),
            Some(json!({ "usage": "both" })),
            &[(
                "x-lorx-step-up",
                step["step_up_id"].as_str().unwrap().to_owned(),
            )],
        )
        .await;
    assert_eq!(res.status(), 200);
    // Mail goes out in the background: wait for it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let told = server
            .mail
            .sent()
            .into_iter()
            .filter(|m| m.to == "anna@lorx.test" && m.subject.contains("SSH key was added"))
            .count();
        if told == 2 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "once when added, once when it could push: {told}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Renaming is not.
    let res = anna
        .send(
            Method::PATCH,
            &format!("/api/v1/user/keys/{id}"),
            Some(json!({ "name": "renamed" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    // A token cannot manage keys.
    let res = reqwest::Client::new()
        .get(server.url("/api/v1/user/keys"))
        .bearer_auth("lorx_pat_notarealtoken")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

// ---- signatures ------------------------------------------------------------------------------

/// git in `dir`, with no user config, as `email`, signing with `key` when given.
fn git(dir: &Path, email: &str, key: Option<&Path>, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "Anna")
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", "Anna")
        .env("GIT_COMMITTER_EMAIL", email);
    if let Some(k) = key {
        cmd.args(["-c", "gpg.format=ssh", "-c"])
            .arg(format!("user.signingkey={}", k.display()));
    }
    let out = cmd.args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn commit(dir: &Path, email: &str, key: Option<&Path>, file: &str) -> String {
    std::fs::write(dir.join(file), file).unwrap();
    git(dir, email, None, &["add", "."]);
    let mut args = vec!["commit", "-qm", file];
    if key.is_some() {
        args.push("-S");
    }
    git(dir, email, key, &args);
    git(dir, email, None, &["rev-parse", "HEAD"])
}

async fn signature_of(web: &WebClient, sha: &str) -> Value {
    let res = web
        .get(&format!("/api/v1/repos/anna/app/commits/{sha}"))
        .await;
    assert_eq!(res.status(), 200);
    res.json::<Value>().await.unwrap()["commit"]["signature"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signed_commits_and_tags_are_verified_against_registered_keys() {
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
    let keydir = tempfile::tempdir().unwrap();
    let (key, public) = keygen(keydir.path(), "signing", "ed25519", None);
    let fp = fingerprint(&public);

    let scratch = Git::new(server.scratch());
    let remote = server
        .base_url()
        .replacen("http://", &format!("http://x-token:{secret}@"), 1)
        + "/anna/app.git";
    scratch.run(&["clone", "-q", &remote, "work"]);
    let work = server.scratch().join("work");
    let me = "anna@lorx.test";

    let signed = commit(&work, me, Some(&key), "signed.txt");
    let unsigned = commit(&work, me, None, "unsigned.txt");
    let elsewhere = commit(&work, "anna@elsewhere.example", Some(&key), "elsewhere.txt");
    // The signed commit with its message changed afterwards, signature kept.
    let raw = git(&work, me, None, &["cat-file", "commit", &signed]);
    let forged_text = raw.replace("signed.txt", "forged.txt") + "\n";
    let mut hash = Command::new("git")
        .current_dir(&work)
        .args(["hash-object", "-t", "commit", "-w", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    hash.stdin
        .take()
        .unwrap()
        .write_all(forged_text.as_bytes())
        .unwrap();
    let forged = String::from_utf8(hash.wait_with_output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_owned();
    git(&work, me, None, &["branch", "forged", &forged]);
    // A signed annotated tag, and an unsigned one.
    git(
        &work,
        me,
        Some(&key),
        &["tag", "-s", "v1", "-m", "v1", &signed],
    );
    git(&work, me, None, &["tag", "-a", "v0", "-m", "v0", &signed]);
    git(
        &work,
        me,
        None,
        &["push", "-q", "origin", "main", "forged", "v1", "v0"],
    );

    // git's own view, as the reference: which signatures are sound at all.
    let allowed = keydir.path().join("allowed");
    std::fs::write(&allowed, format!("{me} namespaces=\"git\" {public}\n")).unwrap();
    let verify = |sha: &str| {
        Command::new("git")
            .current_dir(&work)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["-c", "gpg.format=ssh", "-c"])
            .arg(format!("gpg.ssh.allowedSignersFile={}", allowed.display()))
            .args(["verify-commit", sha])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(verify(&signed), "git accepts the signed commit");
    assert!(!verify(&forged), "and refuses the forged one");

    // Before the key is registered: a sound signature by nobody Lorx knows.
    let s = signature_of(&anna, &signed).await;
    assert_eq!(
        (
            s["format"].as_str(),
            s["verified"].as_bool(),
            s["reason"].as_str(),
            s["key_fingerprint"].as_str()
        ),
        (
            Some("ssh"),
            Some(false),
            Some("unknown_key"),
            Some(fp.as_str())
        )
    );
    assert!(signature_of(&anna, &unsigned).await.is_null());

    // Registered for signing: verified, and signed by anna.
    assert_eq!(
        add_key(&anna, &public, "signing", "signing").await.status(),
        201
    );
    let s = signature_of(&anna, &signed).await;
    assert_eq!(
        (
            s["verified"].as_bool(),
            s["reason"].as_str(),
            s["signer"].as_str()
        ),
        (Some(true), Some("valid"), Some("anna"))
    );
    // An address anna's account does not have.
    let s = signature_of(&anna, &elsewhere).await;
    assert_eq!(
        (s["verified"].as_bool(), s["reason"].as_str()),
        (Some(false), Some("email_mismatch"))
    );
    assert!(
        s["signer"].is_null(),
        "an unverified signature names no one: anyone can register a public key"
    );
    // Changed after signing.
    let s = signature_of(&anna, &forged).await;
    assert_eq!(
        (s["verified"].as_bool(), s["reason"].as_str()),
        (Some(false), Some("bad_signature"))
    );

    // The history lists them the same way.
    let log: Value = anna
        .get("/api/v1/repos/anna/app/commits?ref=main")
        .await
        .json()
        .await
        .unwrap();
    let by_sha = |sha: &str| {
        log["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["sha"] == sha)
            .unwrap()["signature"]
            .clone()
    };
    assert_eq!(by_sha(&signed)["verified"], true);
    assert!(by_sha(&unsigned).is_null());
    assert_eq!(by_sha(&elsewhere)["reason"], "email_mismatch");

    // Blame names the same commits, resolved the same way.
    let blame: Value = anna
        .get("/api/v1/repos/anna/app/blame?ref=main&path=signed.txt")
        .await
        .json()
        .await
        .unwrap();
    let blamed = blame["commits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["sha"] == signed.as_str())
        .unwrap();
    assert_eq!(blamed["signature"]["verified"], true, "{blame}");
    assert_eq!(blamed["signature"]["signer"], "anna");

    // Tags: the signed one is verified, the unsigned one has no signature.
    let tags: Value = anna
        .get("/api/v1/repos/anna/app/refs?kind=tag")
        .await
        .json()
        .await
        .unwrap();
    let tag = |name: &str| {
        tags["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()["signature"]
            .clone()
    };
    assert_eq!(tag("v1")["verified"], true, "{tags}");
    assert!(tag("v0").is_null());

    // A key for git over SSH only does not vouch for signatures.
    let id = keys(&anna).await[0]["id"].as_str().unwrap().to_owned();
    let res = anna
        .send(
            Method::PATCH,
            &format!("/api/v1/user/keys/{id}"),
            Some(json!({ "usage": "auth" })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let s = signature_of(&anna, &signed).await;
    assert_eq!(
        (s["verified"].as_bool(), s["reason"].as_str()),
        (Some(false), Some("not_signing_key"))
    );

    // Removed: unknown again.
    anna.send(Method::DELETE, &format!("/api/v1/user/keys/{id}"), None)
        .await;
    assert_eq!(signature_of(&anna, &signed).await["reason"], "unknown_key");
}
