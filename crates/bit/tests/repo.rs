//! `bit repo create | list` against a real server: a checkout becomes a repository on Lorx with
//! every branch and tag, in one command, with the sign-in from `bit auth login`.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use lorx_testkit::{TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["home", "config", "keyring", "work"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        std::fs::write(
            dir.path().join("gitconfig"),
            "[user]\n\tname = Anna\n\temail = anna@example.com\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        Self { dir }
    }

    fn path(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }

    fn env(&self, c: &mut Command) {
        c.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LORX_TEST_KEYRING_DIR", self.path("keyring"))
            .env("LORX_NO_BROWSER", "1");
    }

    fn bit(&self, dir: &Path, args: &[&str]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        self.env(&mut c);
        c.current_dir(dir).args(args).output().unwrap()
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let mut c = Command::new("git");
        self.env(&mut c);
        let out = c.current_dir(dir).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Signs bit in to `server` with a personal access token.
    fn login(&self, server: &TestServer, token: &str) {
        let mut child = {
            let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
            self.env(&mut c);
            c.args(["auth", "login", &server.base_url(), "--with-token"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{token}\n").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

async fn token(anna: &WebClient, create_repos: bool) -> String {
    let res = anna
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "laptop", "expires_in_days": 7, "repo_scope": "all_mine",
                    "permissions": { "code": "write", "create_repos": create_repos } }),
        )
        .await;
    assert_eq!(res.status(), 201);
    res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_checkout_becomes_a_repository_with_every_branch_and_tag() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let pat = token(&anna, true).await;
    let base = server.base_url();
    let m = Machine::new();
    let work = m.path("work");
    tokio::task::block_in_place(|| {
        m.login(&server, &pat);
        m.git(&work, &["init", "-q"]);
        std::fs::write(work.join("README.md"), "# Demo\n").unwrap();
        m.git(&work, &["add", "-A"]);
        m.git(&work, &["commit", "-qm", "first"]);
        m.git(&work, &["tag", "v1"]);
        m.git(&work, &["switch", "-qc", "feature"]);
        std::fs::write(work.join("b.txt"), "b\n").unwrap();
        m.git(&work, &["add", "-A"]);
        m.git(&work, &["commit", "-qm", "b"]);

        let out = m.bit(
            &work,
            &[
                "repo", "create", "demo", "--public", "-d", "A demo", "--push", "--host", &base,
            ],
        );
        assert!(out.status.success(), "{}", text(&out));
        assert!(
            text(&out).contains("Created anna/demo (public)"),
            "{}",
            text(&out)
        );

        // The server has every branch and the tag, at the checkout's commits.
        let remote = m.git(&work, &["ls-remote", "lorx"]);
        for (r, local) in [
            ("refs/heads/main", "main"),
            ("refs/heads/feature", "feature"),
            ("refs/tags/v1", "v1"),
        ] {
            let sha = m.git(&work, &["rev-parse", local]);
            assert!(remote.contains(&format!("{sha}\t{r}")), "{r}: {remote}");
        }

        let out = m.bit(&work, &["repo", "list", "--host", &base]);
        assert!(out.status.success(), "{}", text(&out));
        let listed = text(&out);
        assert!(
            listed.contains("demo") && listed.contains("public") && listed.contains("A demo"),
            "{listed}"
        );
    });
    let repo: Value = anna
        .get("/api/v1/repos/anna/demo")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (repo["visibility"].as_str(), repo["description"].as_str()),
        (Some("public"), Some("A demo"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_not_granted_it_cannot_create_and_nothing_is_left_behind() {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let pat = token(&anna, false).await;
    let base = server.base_url();
    let m = Machine::new();
    let work = m.path("work");
    tokio::task::block_in_place(|| {
        m.login(&server, &pat);
        m.git(&work, &["init", "-q"]);
        let out = m.bit(
            &work,
            &["repo", "create", "nope", "--push", "--host", &base],
        );
        assert!(!out.status.success());
        // The server's own words, with its code.
        assert!(text(&out).contains("(forbidden)"), "{}", text(&out));
        // No remote was added for a repository that does not exist.
        let remotes = m.git(&work, &["remote"]);
        assert!(!remotes.contains("lorx"), "{remotes}");
    });
    assert_eq!(anna.get("/api/v1/repos/anna/nope").await.status(), 404);
}
