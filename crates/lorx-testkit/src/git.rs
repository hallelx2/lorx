use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// Fails the test with a clear message unless git is installed and new enough for the server.
pub fn require_git() -> (u32, u32) {
    let out = Command::new("git")
        .arg("--version")
        .output()
        .expect("git is not installed; Lorx tests need git on PATH");
    check_git_version(&String::from_utf8_lossy(&out.stdout)).unwrap_or_else(|why| panic!("{why}"))
}

/// The oldest git the server works with. It creates repositories with `git init --ref-format`
/// (2.45) and rebases change requests with `git replay --ref … --ref-action=print`: measured
/// 2026-10-06, git 2.47, 2.49 and 2.52 refuse `--ref`, 2.54 and 2.56 take it (2.53 unmeasured).
pub const MIN_GIT: (u32, u32) = (2, 54);

/// `git --version`'s output as (major, minor), or why it won't do. On an older git every test
/// that makes a repository fails with an unrelated-looking 500 (HAL-2156): this says why, once.
pub fn check_git_version(text: &str) -> Result<(u32, u32), String> {
    let version = text
        .trim()
        .trim_start_matches("git version ")
        .split_whitespace()
        .next()
        .unwrap_or("");
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    if found >= MIN_GIT {
        Ok(found)
    } else {
        Err(format!(
            "git {version} is older than the {}.{} Lorx needs (the server runs `git init \
             --ref-format` and `git replay --ref --ref-action`); install a newer git (the runner \
             machines build it with deploy/gcp/build-git.sh)",
            MIN_GIT.0, MIN_GIT.1
        ))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_older_than_the_server_needs_is_named_with_the_version() {
        let why = check_git_version("git version 2.39.5\n").unwrap_err();
        assert!(why.contains("git 2.39.5 is older than the 2.54"), "{why}");
        assert!(check_git_version("git version 2.52.0").is_err());
        assert!(check_git_version("git version 2.47.3").is_err());
        assert_eq!(check_git_version("git version 2.54.0"), Ok((2, 54)));
        assert_eq!(
            check_git_version("git version 2.55.0.windows.1"),
            Ok((2, 55))
        );
        assert_eq!(
            check_git_version("git version 3.0.1 (Apple Git-200)"),
            Ok((3, 0))
        );
        assert!(check_git_version("").is_err());
    }
}
