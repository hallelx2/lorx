//! HAL-1682: `bit setup`, on a machine of its own: a fresh home, a fresh git config, git found
//! on a PATH the test controls (or not at all, or too old).

#![cfg(unix)]

use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
};

struct Machine {
    home: tempfile::TempDir,
    /// A PATH with git on it, or `None` for one without.
    path: Option<String>,
}

fn real_git_dir() -> PathBuf {
    let out = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())
        .parent()
        .unwrap()
        .to_owned()
}

impl Machine {
    fn with_git() -> Self {
        let home = tempfile::tempdir().unwrap();
        Machine {
            path: Some(real_git_dir().display().to_string()),
            home,
        }
    }

    fn without_git() -> Self {
        Machine {
            home: tempfile::tempdir().unwrap(),
            path: None,
        }
    }

    /// git that reports this version and does nothing else.
    fn with_git_version(v: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join("fakebin");
        std::fs::create_dir_all(&bin).unwrap();
        let git = bin.join("git");
        std::fs::write(&git, format!("#!/bin/sh\necho 'git version {v}'\n")).unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        Machine {
            path: Some(bin.display().to_string()),
            home,
        }
    }

    fn gitconfig(&self) -> PathBuf {
        self.home.path().join(".gitconfig")
    }

    fn bit(&self, args: &[&str]) -> Output {
        let h = self.home.path();
        Command::new(env!("CARGO_BIN_EXE_bit"))
            .args(args)
            .env_clear()
            .env("HOME", h)
            .env(
                "PATH",
                self.path
                    .clone()
                    .unwrap_or_else(|| h.join("nothing").display().to_string()),
            )
            .env("XDG_CONFIG_HOME", h.join("config"))
            .env("GIT_CONFIG_GLOBAL", self.gitconfig())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LORX_TEST_KEYRING_DIR", h.join("keyring"))
            .env("BIT_NO_UPDATE_CHECK", "1")
            // Nowhere real to sign in to.
            .env("LORX_HOST", "http://127.0.0.1:9")
            .output()
            .unwrap()
    }

    fn config(&self, key: &str) -> Option<String> {
        let out = Command::new(real_git_dir().join("git"))
            .args(["config", "--file"])
            .arg(self.gitconfig())
            .args(["--get", key])
            .output()
            .unwrap();
        let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!v.is_empty()).then_some(v)
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_fresh_machine_is_set_up_with_the_answers_given() {
    let m = Machine::with_git();
    let out = m.bit(&[
        "setup",
        "--yes",
        "--no-login",
        "--name",
        "Ada Lovelace",
        "--email",
        "ada@example.com",
    ]);
    let t = text(&out);
    // Not signed in is left to do, so setup says so and exits 1; everything else is done.
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("ok   git "), "{t}");
    assert_eq!(m.config("user.name").as_deref(), Some("Ada Lovelace"));
    assert_eq!(m.config("user.email").as_deref(), Some("ada@example.com"));
    assert_eq!(m.config("init.defaultBranch").as_deref(), Some("main"));
    assert_eq!(m.config("push.autoSetupRemote").as_deref(), Some("true"));
    assert!(t.contains("not signed in"), "{t}");
    // And it doesn't call that done.
    assert!(t.contains("Almost"), "{t}");
    assert!(!t.contains("All set"), "{t}");

    // Again: nothing to change, and the chosen values are shown as they are.
    let again = m.bit(&["setup", "--yes", "--no-login"]);
    let t = text(&again);
    assert!(t.contains("commits are by Ada Lovelace (user.name)"), "{t}");
    assert!(!t.contains("changed"), "{t}");
}

#[test]
fn a_setting_already_made_is_kept_unless_asked_to_change_it() {
    let m = Machine::with_git();
    std::fs::write(
        m.gitconfig(),
        "[user]\n\tname = Grace\n\temail = grace@example.com\n[init]\n\tdefaultBranch = trunk\n",
    )
    .unwrap();
    let t = text(&m.bit(&["setup", "--yes", "--no-login"]));
    assert_eq!(m.config("user.name").as_deref(), Some("Grace"), "{t}");
    assert_eq!(
        m.config("init.defaultBranch").as_deref(),
        Some("trunk"),
        "{t}"
    );
    let t = text(&m.bit(&[
        "setup",
        "--yes",
        "--no-login",
        "--default-branch",
        "main",
        "--email",
        "g@example.org",
    ]));
    assert_eq!(
        m.config("init.defaultBranch").as_deref(),
        Some("main"),
        "{t}"
    );
    assert_eq!(
        m.config("user.email").as_deref(),
        Some("g@example.org"),
        "{t}"
    );
    assert!(t.contains("(user.email, changed)"), "{t}");
    // Not an email: refused, nothing written.
    let out = m.bit(&["setup", "--yes", "--no-login", "--email", "not an email"]);
    assert!(!out.status.success());
    assert_eq!(m.config("user.email").as_deref(), Some("g@example.org"));
}

#[test]
fn check_reports_and_changes_nothing() {
    let m = Machine::with_git();
    let out = m.bit(&["setup", "--check"]);
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("git has no user.name"), "{t}");
    assert!(t.contains("git has no user.email"), "{t}");
    assert!(t.contains("init.defaultBranch is unset"), "{t}");
    assert!(t.contains("Some things need doing"), "{t}");
    assert!(
        !m.gitconfig().exists()
            || std::fs::read_to_string(m.gitconfig())
                .unwrap()
                .trim()
                .is_empty(),
        "--check wrote to the git config"
    );
}

#[test]
fn without_git_setup_says_how_to_install_it_and_commands_say_so_plainly() {
    let m = Machine::without_git();
    let out = m.bit(&["setup", "--check"]);
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("git isn't installed"), "{t}");
    assert!(t.contains("Install it: "), "{t}");

    for args in [&["cr", "list"][..], &["status"][..], &["run", "--list"][..]] {
        let out = m.bit(args);
        let t = text(&out);
        assert!(!out.status.success(), "{args:?}");
        assert!(
            t.contains("git isn't installed") && t.contains("bit setup"),
            "{args:?}: {t}"
        );
        assert!(!t.contains("os error"), "{args:?}: {t}");
    }
    // What doesn't need git still works: help, and the API-only commands, which fail here only
    // because nothing is listening, not for want of git.
    assert!(m.bit(&["--help"]).status.success());
    for args in [
        &["repo", "list", "--host", "http://127.0.0.1:9"][..],
        &["auth", "status"][..],
    ] {
        let t = text(&m.bit(args));
        assert!(!t.contains("git isn't installed"), "{args:?}: {t}");
    }
}

#[test]
fn a_git_too_old_is_named_with_the_version_needed() {
    let m = Machine::with_git_version("2.20.1");
    let out = m.bit(&["setup", "--check"]);
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(
        t.contains("git 2.20.1 is older than bit needs (2.28 or newer)"),
        "{t}"
    );
}

#[test]
fn without_a_terminal_setup_asks_for_flags_rather_than_guessing() {
    let m = Machine::with_git();
    let out = m.bit(&["setup", "--no-login"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    assert!(t.contains("--yes"), "{t}");
    assert!(m.config("user.name").is_none());
}
