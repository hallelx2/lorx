//! HAL-1584: `bit cr` against a real server. bit runs as its own process with its own HOME, git
//! config and test keychain, signed in with a personal access token, in a clone whose `origin` is
//! the test server: the repository comes from that remote, as it would for a person.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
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

    /// Runs bit in `dir`, returning its output (stdout then stderr) and whether it succeeded.
    fn bit_in(&self, dir: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> (bool, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        self.env(&mut c);
        for (k, v) in extra_env {
            c.env(k, v);
        }
        let out = c.current_dir(dir).args(args).output().unwrap();
        (out.status.success(), text(&out))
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
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A server, anna signed up with a public repository `app` holding a.txt on main, and a machine
/// signed in as anna with a token, with a clone in `work/app`.
struct Fixture {
    server: TestServer,
    anna: WebClient,
    machine: Machine,
    app: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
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
            .post(
                "/api/v1/user/tokens",
                json!({ "name": "laptop", "expires_in_days": 7, "repo_scope": "all_mine",
                        "permissions": { "code": "write", "change_requests": "write" } }),
            )
            .await;
        let pat = res.json::<Value>().await.unwrap()["secret"]
            .as_str()
            .unwrap()
            .to_owned();
        let machine = Machine::new();
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        machine.env(&mut c);
        let mut child = c
            .args(["auth", "login", &server.base_url(), "--with-token"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{pat}\n").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out));
        let work = machine.path("work");
        machine.git(
            &work,
            &[
                "clone",
                "-q",
                &format!("{}/anna/app.git", server.base_url()),
                "app",
            ],
        );
        let app = work.join("app");
        let f = Self {
            server,
            anna,
            machine,
            app,
        };
        f.write("a.txt", "one\ntwo\nthree\n");
        f.commit("add a");
        f.git(&["push", "-q", "origin", "main"]);
        f
    }

    fn git(&self, args: &[&str]) -> String {
        self.machine.git(&self.app, args)
    }

    fn bit(&self, args: &[&str]) -> (bool, String) {
        self.machine.bit_in(&self.app, args, &[])
    }

    /// bit, which must succeed.
    fn ok(&self, args: &[&str]) -> String {
        let (ok, out) = self.bit(args);
        assert!(ok, "bit {args:?} failed:\n{out}");
        no_secrets(&out);
        out
    }

    /// bit, which must fail.
    fn fails(&self, args: &[&str]) -> String {
        let (ok, out) = self.bit(args);
        assert!(!ok, "bit {args:?} succeeded:\n{out}");
        no_secrets(&out);
        out
    }

    fn write(&self, file: &str, body: &str) {
        std::fs::write(self.app.join(file), body).unwrap();
    }

    fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// A branch off main with one commit adding `file`, pushed, and back on main.
    fn branch(&self, name: &str, file: &str) {
        self.git(&["switch", "-qc", name, "main"]);
        self.write(file, &format!("{name}\n"));
        self.commit(&format!("add {file}"));
        self.git(&["push", "-q", "origin", name]);
        self.git(&["switch", "-q", "main"]);
    }

    /// Opens a change request from `head` through the API.
    async fn open(&self, head: &str, title: &str) -> u64 {
        let res = self
            .anna
            .post(
                "/api/v1/repos/anna/app/crs",
                json!({ "head": head, "title": title, "body": "" }),
            )
            .await;
        assert_eq!(res.status(), 201);
        res.json::<Value>().await.unwrap()["number"]
            .as_u64()
            .unwrap()
    }

    async fn cr(&self, n: u64) -> Value {
        self.anna
            .get(&format!("/api/v1/repos/anna/app/crs/{n}"))
            .await
            .json()
            .await
            .unwrap()
    }

    /// What the server has on a branch, or `None`.
    fn remote_sha(&self, branch: &str) -> Option<String> {
        self.git(&["ls-remote", "origin", &format!("refs/heads/{branch}")])
            .split_whitespace()
            .next()
            .map(str::to_owned)
    }
}

fn no_secrets(text: &str) {
    for prefix in ["lorx_at_", "lorx_rt_", "lorx_pat_"] {
        assert!(!text.contains(prefix), "a {prefix} token leaked:\n{text}");
    }
}

/// Runs the blocking bit calls of a test off the async runtime the server runs on.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn create_pushes_the_branch_and_takes_the_commit_message() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-qc", "feature"]);
        g.write("b.txt", "b\n");
        g.git(&["add", "-A"]);
        g.git(&["commit", "-qm", "Add b\n\nb is for bananas."]);
        g.ok(&["cr", "create"])
    })
    .await;
    assert!(
        out.contains("feature is not on origin yet: pushing it (git push -u origin feature)"),
        "{out}"
    );
    assert!(
        out.contains("Opened change request #1 in anna/app: Add b"),
        "{out}"
    );
    assert!(out.contains("feature → main"), "{out}");
    let cr = f.cr(1).await;
    assert_eq!(cr["title"], "Add b");
    assert_eq!(cr["body"], "b is for bananas.");
    assert_eq!(cr["base"]["ref"], "main");
    assert_eq!(cr["state"], "open");
    assert_eq!(
        f.remote_sha("feature").as_deref(),
        Some(f.git(&["rev-parse", "HEAD"]).as_str())
    );
    assert_eq!(
        f.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature",
        "pushed with -u"
    );

    // The same branch again: the server's answer, explained.
    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "create"])).await;
    assert!(out.contains("change_request_exists"), "{out}");
    assert!(out.contains("already open for these branches"), "{out}");

    // Two commits, the second not pushed yet: the editor asks for the title, and the branch
    // is pushed because the server's copy is behind.
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-qc", "two", "main"]);
        g.write("c.txt", "c\n");
        g.commit("add c");
        g.git(&["push", "-q", "origin", "two"]);
        g.write("d.txt", "d\n");
        g.commit("add d");
        let editor = g.machine.path("editor.sh");
        std::fs::write(
            &editor,
            "#!/bin/sh\ngrep -q 'add c' \"$1\" && grep -q 'add d' \"$1\" || exit 1\n{ printf 'Add c and d\\n\\n## Testing\\n\\nTwo files.\\n'; cat \"$1\"; } > \"$1.new\" && mv \"$1.new\" \"$1\"\n",
        )
        .unwrap();
        std::fs::set_permissions(
            &editor,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        g.machine.bit_in(
            &g.app,
            &["cr", "create", "--draft", "--base", "main"],
            &[("GIT_EDITOR", editor.to_str().unwrap())],
        )
    })
    .await;
    assert!(out.0, "{}", out.1);
    assert!(
        out.1
            .contains("origin/two is behind your branch: pushing it"),
        "{}",
        out.1
    );
    assert!(
        out.1.contains("Opened draft change request #2"),
        "{}",
        out.1
    );
    let cr = f.cr(2).await;
    assert_eq!(
        (
            cr["title"].as_str(),
            cr["body"].as_str(),
            cr["state"].as_str()
        ),
        // The heading stays: only what is below the scissors line is left out.
        (
            Some("Add c and d"),
            Some("## Testing\n\nTwo files."),
            Some("draft")
        )
    );

    // Flags win over the commit, and a body can come from stdin.
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-qc", "three", "main"]);
        g.write("e.txt", "e\n");
        g.commit("add e");
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        g.machine.env(&mut c);
        let mut child = c
            .current_dir(&g.app)
            .args(["cr", "create", "--title", "Custom", "--body-file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"From stdin.\n")
            .unwrap();
        text(&child.wait_with_output().unwrap())
    })
    .await;
    assert!(out.contains("Opened change request #3"), "{out}");
    let cr = f.cr(3).await;
    assert_eq!(
        (cr["title"].as_str(), cr["body"].as_str()),
        (Some("Custom"), Some("From stdin.\n"))
    );

    // A description from stdin on a branch of several commits: the editor would have no
    // terminal, so bit asks for --title instead, before pushing anything.
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-qc", "four", "main"]);
        g.write("f.txt", "f\n");
        g.commit("add f");
        g.write("g.txt", "g\n");
        g.commit("add g");
        let mut c = Command::new(env!("CARGO_BIN_EXE_bit"));
        g.machine.env(&mut c);
        let mut child = c
            .current_dir(&g.app)
            .args(["cr", "create", "-F", "-"])
            .env("GIT_EDITOR", "false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"Notes.\n").unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.success(),
            text(&out),
            g.git(&["ls-remote", "origin", "four"]),
        )
    })
    .await;
    assert!(!out.0, "{}", out.1);
    assert!(out.1.contains("with -F -, pass --title too"), "{}", out.1);
    assert!(out.2.is_empty(), "nothing is pushed: {}", out.2);

    // On the base itself, there is nothing to open.
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-q", "main"]);
        g.fails(&["cr", "create"])
    })
    .await;
    assert!(out.contains("you are on main"), "{out}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_view_diff_and_checkout() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || {
        g.branch("feature", "b.txt");
        g.branch("other", "c.txt");
    })
    .await;
    let one = f.open("feature", "Add b").await;
    let res = f
        .anna
        .send(
            reqwest::Method::PATCH,
            &format!("/api/v1/repos/anna/app/crs/{one}"),
            Some(json!({ "body": "Why b matters.\n\nMore." })),
        )
        .await;
    assert_eq!(res.status(), 200);
    let two = f.open("other", "Add c").await;

    let g = f.clone();
    let (list, all, limited, json_out, by_other) = blocking(move || {
        (
            g.ok(&["cr", "list"]),
            g.ok(&["cr", "list", "--state", "all"]),
            g.ok(&["cr", "list", "--limit", "1"]),
            g.ok(&["cr", "list", "--json"]),
            g.ok(&["cr", "list", "--author", "nobody"]),
        )
    })
    .await;
    // Not a terminal: one tab-separated line each, newest first.
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines.len(), 2, "{list}");
    assert!(
        lines[0].starts_with(&format!("{two}\tAdd c\tother\tmain\tanna\topen\t")),
        "{list}"
    );
    assert!(
        lines[1].starts_with(&format!("{one}\tAdd b\tfeature\tmain\tanna\topen\t")),
        "{list}"
    );
    assert_eq!(all.lines().count(), 2);
    assert_eq!(limited.lines().count(), 1, "{limited}");
    let parsed: Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 2);
    assert!(by_other.contains("No open change requests"), "{by_other}");

    let g = f.clone();
    let view = blocking(move || g.ok(&["cr", "view", &one.to_string()])).await;
    for want in [
        "Add b #1",
        "open · anna wants to merge feature into main",
        "Mergeable: merges cleanly",
        "Why b matters.",
        "Revisions (1)",
        "Timeline",
        "anna opened it",
        "anna edited the description",
    ] {
        assert!(view.contains(want), "{want:?} in:\n{view}");
    }

    let g = f.clone();
    let (diff, names) = blocking(move || {
        (
            g.ok(&["cr", "diff", "1"]),
            g.ok(&["cr", "diff", "1", "--name-only"]),
        )
    })
    .await;
    assert_eq!(
        diff,
        "diff --git a/b.txt b/b.txt\nnew file\n--- /dev/null\n+++ b/b.txt\n@@ -0,0 +1 @@\n+feature\n"
    );
    assert_eq!(names, "b.txt\n");

    // Checkout into a fresh clone that has never seen the branch.
    let g = f.clone();
    blocking(move || {
        let work = g.machine.path("work");
        g.machine.git(
            &work,
            &[
                "clone",
                "-q",
                &format!("{}/anna/app.git", g.server.base_url()),
                "second",
            ],
        );
        let second = work.join("second");
        let head = g.git(&["rev-parse", "feature"]);
        let (ok, out) = g.machine.bit_in(&second, &["cr", "checkout", "1"], &[]);
        assert!(ok, "{out}");
        assert!(out.contains("Switched to a new branch feature"), "{out}");
        assert_eq!(g.machine.git(&second, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            g.machine
                .git(&second, &["rev-parse", "--abbrev-ref", "HEAD@{upstream}"]),
            "origin/feature"
        );
        let (ok, out) = g.machine.bit_in(&second, &["cr", "co", "1"], &[]);
        assert!(ok && out.contains("already at"), "{out}");
        // A local commit the head does not have: refused, then replaced with --force.
        std::fs::write(second.join("x.txt"), "x\n").unwrap();
        g.machine.git(&second, &["add", "-A"]);
        g.machine.git(&second, &["commit", "-qm", "local"]);
        let (ok, out) = g.machine.bit_in(&second, &["cr", "checkout", "1"], &[]);
        assert!(!ok && out.contains("--force"), "{out}");
        let (ok, out) = g
            .machine
            .bit_in(&second, &["cr", "checkout", "1", "--force"], &[]);
        assert!(ok, "{out}");
        assert_eq!(g.machine.git(&second, &["rev-parse", "HEAD"]), head);
        // Another name for the local branch.
        let (ok, out) = g
            .machine
            .bit_in(&second, &["cr", "checkout", "2", "-b", "review-2"], &[]);
        assert!(ok, "{out}");
        assert_eq!(
            g.machine.git(&second, &["branch", "--show-current"]),
            "review-2"
        );
    })
    .await;

    // Outside any checkout, --repo names the repository; unknown numbers show the server's code.
    let g = f.clone();
    blocking(move || {
        let home = g.machine.path("home");
        let (ok, out) = g
            .machine
            .bit_in(&home, &["cr", "list", "--repo", "anna/app"], &[]);
        assert!(ok && out.lines().count() == 2, "{out}");
        let (ok, out) = g.machine.bit_in(&home, &["cr", "list"], &[]);
        assert!(!ok && out.contains("--repo owner/name"), "{out}");
        let out = g.fails(&["cr", "view", "99"]);
        assert!(
            out.contains("Change request not found. [404 not_found]"),
            "{out}"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn merge_each_way() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || {
        g.branch("m", "m.txt");
        g.branch("s", "s.txt");
        g.git(&["switch", "-qc", "r", "main"]);
        g.write("r1.txt", "1\n");
        g.commit("r one");
        g.write("r2.txt", "2\n");
        g.commit("r two");
        g.git(&["push", "-q", "origin", "r"]);
        g.git(&["switch", "-q", "main"]);
    })
    .await;
    let m = f.open("m", "Merge me").await;
    let s = f.open("s", "Squash me").await;
    let r = f.open("r", "Rebase me").await;

    let g = f.clone();
    let out = blocking(move || g.ok(&["cr", "merge", &m.to_string()])).await;
    assert!(
        out.contains(&format!("Merged #{m} into main (merge) as")),
        "{out}"
    );
    let main = f.remote_sha("main").unwrap();
    assert_eq!(f.git(&["fetch", "-q", "origin"]), "", "fetch the merges");
    assert_eq!(
        f.git(&["log", "-1", "--format=%P", &main])
            .split_whitespace()
            .count(),
        2,
        "a merge commit"
    );
    assert_eq!(f.cr(m).await["state"], "merged");

    // Squash, with its own title, deleting the branch: on the server and here, where it was
    // checked out and holds nothing more.
    let g = f.clone();
    let out = blocking(move || {
        g.git(&["switch", "-q", "s"]);
        g.ok(&[
            "cr",
            "merge",
            &s.to_string(),
            "--squash",
            "--delete-branch",
            "--subject",
            "Squashed s",
        ])
    })
    .await;
    assert!(
        out.contains(&format!("Merged #{s} into main (squash)")),
        "{out}"
    );
    assert!(out.contains("Deleted the branch s on"), "{out}");
    assert!(out.contains("Switched to main."), "{out}");
    assert!(out.contains("Deleted your local branch s."), "{out}");
    assert_eq!(f.remote_sha("s"), None);
    assert_eq!(f.git(&["branch", "--show-current"]), "main");
    let main = f.remote_sha("main").unwrap();
    assert_eq!(f.git(&["rev-parse", "HEAD"]), main, "main fast-forwarded");
    assert_eq!(
        f.git(&["log", "-1", "--format=%s|%P", &main])
            .split('|')
            .next(),
        Some("Squashed s")
    );
    assert_eq!(
        f.git(&["log", "-1", "--format=%P", &main])
            .split_whitespace()
            .count(),
        1,
        "one parent"
    );

    // A rebase keeps each commit's message, so a subject is refused before asking.
    let g = f.clone();
    let out =
        blocking(move || g.fails(&["cr", "merge", &r.to_string(), "--rebase", "-s", "x"])).await;
    assert!(
        out.contains("a rebase keeps each commit's own message"),
        "{out}"
    );
    let g = f.clone();
    let out = blocking(move || g.ok(&["cr", "merge", &r.to_string(), "--rebase"])).await;
    assert!(
        out.contains(&format!("Merged #{r} into main (rebase)")),
        "{out}"
    );
    let main = f.remote_sha("main").unwrap();
    f.git(&["fetch", "-q", "origin"]);
    assert_eq!(
        f.git(&["log", "-2", "--format=%s", &main]),
        "r two\nr one",
        "the commits replayed"
    );

    // Merged already: the code, in plain words.
    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "merge", &m.to_string()])).await;
    assert!(out.contains("change_request_closed"), "{out}");
    assert!(out.contains("already closed or merged"), "{out}");

    // Only one method at a time.
    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "merge", "1", "--squash", "--rebase"])).await;
    assert!(out.contains("cannot be used with"), "{out}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conflict_names_its_files_and_close_reopen_revert() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || {
        g.git(&["switch", "-qc", "clash", "main"]);
        g.write("a.txt", "one\nTWO on clash\nthree\n");
        g.commit("clash edits a");
        g.git(&["push", "-q", "origin", "clash"]);
        g.git(&["switch", "-q", "main"]);
        g.write("a.txt", "one\nTWO on main\nthree\n");
        g.commit("main edits a");
        g.git(&["push", "-q", "origin", "main"]);
        g.branch("fine", "f.txt");
    })
    .await;
    let clash = f.open("clash", "Clash").await;
    let fine = f.open("fine", "Fine").await;

    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "merge", &clash.to_string(), "--squash"])).await;
    for want in [
        &format!("cannot merge #{clash}"),
        "[409 conflicts]",
        "conflicts with its base branch",
        "Conflicting files:\n    a.txt",
        &format!("bit cr checkout {clash}, git merge origin/main"),
    ] {
        assert!(out.contains(want), "{want:?} in:\n{out}");
    }
    let g = f.clone();
    let view = blocking(move || g.ok(&["cr", "view", &clash.to_string()])).await;
    assert!(
        view.contains("Mergeable: conflicts with main in:\n  a.txt"),
        "{view}"
    );

    // Close with a reason, then reopen.
    let g = f.clone();
    let (closed, again, reopened) = blocking(move || {
        (
            g.ok(&["cr", "close", &clash.to_string(), "--reason", "not now"]),
            g.fails(&["cr", "close", &clash.to_string()]),
            {
                let n = clash.to_string();
                let closed_list = g.ok(&["cr", "list", "--state", "closed"]);
                (g.ok(&["cr", "reopen", &n]), closed_list)
            },
        )
    })
    .await;
    assert!(
        closed.contains(&format!("Closed #{clash}: Clash")),
        "{closed}"
    );
    assert!(again.contains("409"), "{again}");
    assert!(
        reopened.0.contains(&format!("Reopened #{clash}: Clash")),
        "{}",
        reopened.0
    );
    assert!(
        reopened.1.starts_with(&format!("{clash}\tClash")),
        "{}",
        reopened.1
    );
    let cr = f.cr(clash).await;
    assert_eq!(cr["state"], "open");
    assert!(
        cr["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "closed" && e["data"]["reason"] == "not now")
    );

    // Revert: refused before merging, then a new request that takes it back.
    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "revert", &fine.to_string()])).await;
    assert!(out.contains("not_merged"), "{out}");
    assert!(
        out.contains("Only a merged change request can be reverted"),
        "{out}"
    );
    let g = f.clone();
    let out = blocking(move || {
        g.ok(&["cr", "merge", &fine.to_string()]);
        g.ok(&["cr", "revert", &fine.to_string(), "--draft"])
    })
    .await;
    assert!(
        out.contains(&format!("to revert #{fine}: Revert \"Fine\"")),
        "{out}"
    );
    let n: u64 = out
        .split_whitespace()
        .find_map(|w| w.strip_prefix('#').and_then(|n| n.parse().ok()))
        .unwrap();
    let revert = f.cr(n).await;
    assert_eq!(revert["state"], "draft");
    assert!(
        revert["head"]["ref"]
            .as_str()
            .unwrap()
            .starts_with(&format!("revert-{fine}-"))
    );
    let g = f.clone();
    let view = blocking(move || g.ok(&["cr", "view", &fine.to_string()])).await;
    assert!(
        view.contains(&format!("opened #{n} to revert it")),
        "{view}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_merge_waits_for_ready_then_merges_on_the_server() {
    let f = std::sync::Arc::new(Fixture::new().await);
    let g = f.clone();
    blocking(move || g.branch("later", "l.txt")).await;
    let res = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "later", "title": "Later", "body": "", "draft": true }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let n = res.json::<Value>().await.unwrap()["number"]
        .as_u64()
        .unwrap();

    // A draft cannot merge now.
    let g = f.clone();
    let out = blocking(move || g.fails(&["cr", "merge", &n.to_string()])).await;
    assert!(
        out.contains("[409 draft]") && out.contains("bit cr ready"),
        "{out}"
    );

    let g = f.clone();
    let out = blocking(move || {
        g.ok(&[
            "cr",
            "merge",
            &n.to_string(),
            "--auto",
            "--squash",
            "--delete-branch",
        ])
    })
    .await;
    assert!(out.contains("Auto-merge armed"), "{out}");
    assert!(out.contains("once it is marked ready"), "{out}");
    let cr = f.cr(n).await;
    assert_eq!(cr["auto_merge"]["method"], "squash");
    let g = f.clone();
    let view = blocking(move || g.ok(&["cr", "view", &n.to_string()])).await;
    assert!(
        view.contains("Auto-merge: armed by anna") && view.contains("squash and delete the branch"),
        "{view}"
    );

    // Disarm and arm again.
    let g = f.clone();
    let out = blocking(move || g.ok(&["cr", "merge", &n.to_string(), "--disable-auto"])).await;
    assert!(out.contains("Auto-merge disarmed"), "{out}");
    assert!(f.cr(n).await["auto_merge"].is_null());
    let g = f.clone();
    blocking(move || {
        g.ok(&[
            "cr",
            "merge",
            &n.to_string(),
            "--auto",
            "--squash",
            "--delete-branch",
        ])
    })
    .await;

    // Marking it ready lets it merge, on the server, with no client involved.
    let g = f.clone();
    let out = blocking(move || g.ok(&["cr", "ready", &n.to_string()])).await;
    assert!(out.contains("ready for review"), "{out}");
    let mut state = Value::Null;
    for _ in 0..100 {
        state = f.cr(n).await;
        if state["state"] == "merged" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(state["state"], "merged", "{state}");
    assert_eq!(state["merged_by"], "anna");
    assert_eq!(f.remote_sha("later"), None, "the branch was deleted");
}
