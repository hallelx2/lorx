use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// Fails the test with a clear message unless git 2.x is installed.
pub fn require_git() -> (u32, u32) {
    let out = Command::new("git")
        .arg("--version")
        .output()
        .expect("git is not installed; Lorx tests need git 2.x on PATH");
    let text = String::from_utf8_lossy(&out.stdout);
    let version = text
        .trim()
        .trim_start_matches("git version ")
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_owned();
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    assert!(major >= 2, "Lorx tests need git 2.x, found {text:?}");
    (major, minor)
}

/// Runs git in one directory with a fixed identity and no user or system config, so tests do
/// not depend on the machine they run on.
pub struct Git {
    dir: PathBuf,
}

impl Git {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        std::fs::create_dir_all(dir.as_ref()).expect("create git dir");
        Self {
            dir: dir.as_ref().to_owned(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new("git");
        c.args(args)
            .current_dir(&self.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "Lorx Test")
            .env("GIT_AUTHOR_EMAIL", "test@lorx.invalid")
            .env("GIT_COMMITTER_NAME", "Lorx Test")
            .env("GIT_COMMITTER_EMAIL", "test@lorx.invalid");
        c
    }

    /// Runs git and returns its output, whatever the exit status.
    pub fn output(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run git")
    }

    /// Runs git and panics with its stderr unless it succeeds. Returns trimmed stdout.
    pub fn run(&self, args: &[&str]) -> String {
        let out = self.output(args);
        assert!(
            out.status.success(),
            "git {args:?} failed in {}:\n{}",
            self.dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }
}
