//! Running git on the server's bare repositories.
//!
//! Every invocation goes through [`command`], which isolates git from whoever runs the server:
//! no system or global config (so nobody's `~/.gitconfig` aliases, hooks path or credential
//! helper apply), no terminal prompts, a fixed locale, and a clean environment apart from
//! `PATH`. Repository directories are created in the data directory's scratch space and renamed
//! into place, so a half-initialised repository is never visible at its final path.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use tokio::{io::AsyncWriteExt, process::Command};

/// A git command with a controlled environment. `dir` is the bare repository, given to git as
/// `GIT_DIR`: git then uses exactly that directory and never searches upward, so a damaged or
/// half-removed repository can never resolve to some enclosing checkout (such as the source
/// tree the data directory sits in during development).
///
/// git never outlives the server (HAL-1536). On Linux the kernel kills it when the server
/// dies, and it and everything it starts carry the server's identity in
/// [`crate::reaper::ENV_OWNER`], so a later server's sweep finds and kills whatever is left.
/// The parent-death signal fires when the *thread* that spawned git exits, so git is only
/// ever started from the runtime's own threads, never from a `spawn_blocking` closure, whose
/// thread may retire while git still runs.
pub fn command(dir: Option<&Path>) -> Command {
    let mut c = Command::new("git");
    c.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("HOME", "/nonexistent")
        // Never discover a repository from wherever the server happens to run.
        .env("GIT_CEILING_DIRECTORIES", "/")
        .current_dir("/")
        .env(crate::reaper::ENV_OWNER, crate::reaper::owner_tag())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(target_os = "linux")]
    {
        let server = nix::unistd::getpid();
        // SAFETY: runs in the forked child before exec, and calls only prctl and getppid,
        // both async-signal-safe. The only unsafe code in the workspace.
        #[allow(unsafe_code)]
        unsafe {
            c.pre_exec(move || {
                nix::sys::prctl::set_pdeathsig(nix::sys::signal::Signal::SIGKILL)?;
                // The server may have died between fork and prctl: then no signal is coming.
                if nix::unistd::getppid() != server {
                    return Err(std::io::Error::other(
                        "the server exited while starting git",
                    ));
                }
                Ok(())
            });
        }
    }
    if let Some(d) = dir {
        c.env("GIT_DIR", d);
    }
    c
}

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("could not run git: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("git {args} failed ({status}): {stderr}")]
    Failed {
        args: String,
        status: String,
        stderr: String,
    },
}

/// Runs git and returns its stdout, trimmed; errors carry stderr.
async fn run(
    dir: Option<&Path>,
    args: &[&str],
    envs: &[(&str, &str)],
    stdin: Option<&[u8]>,
) -> Result<String, GitError> {
    let mut c = command(dir);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in envs {
        c.env(k, v);
    }
    if stdin.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c.spawn()?;
    if let Some(input) = stdin {
        let mut pipe = child.stdin.take().expect("piped stdin");
        pipe.write_all(input).await?;
        drop(pipe);
    }
    let out = child.wait_with_output().await?;
    if !out.status.success() {
        return Err(GitError::Failed {
            args: args.join(" "),
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Points each `(name, oid)` ref at its object, creating refs as needed, in one transaction:
/// all of them or none.
pub async fn update_refs(dir: &Path, refs: &[(String, String)]) -> Result<(), GitError> {
    if refs.is_empty() {
        return Ok(());
    }
    let mut input = String::from("start\n");
    for (name, oid) in refs {
        input.push_str(&format!("update {name} {oid}\n"));
    }
    input.push_str("prepare\ncommit\n");
    run(
        Some(dir),
        &["update-ref", "--stdin"],
        &[],
        Some(input.as_bytes()),
    )
    .await
    .map(|_| ())
}

/// Every ref of the repository and what it points at (unpeeled).
pub async fn list_refs(dir: &Path) -> Result<std::collections::HashMap<String, String>, GitError> {
    let out = run(
        Some(dir),
        &["for-each-ref", "--format=%(objectname) %(refname)"],
        &[],
        None,
    )
    .await?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (oid, r) = l.split_once(' ')?;
            Some((r.to_owned(), oid.to_owned()))
        })
        .collect())
}

/// Whether `name` is a valid branch name: printable ASCII, not `HEAD`, `@` or a full ref
/// (`refs/...`), and accepted by git itself.
pub async fn valid_branch_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || !name.bytes().all(|b| b.is_ascii_graphic())
        || name.starts_with('-')
        || name.starts_with("refs/")
        || name == "HEAD"
        || name == "@"
    {
        return false;
    }
    run(
        None,
        &["check-ref-format", &format!("refs/heads/{name}")],
        &[],
        None,
    )
    .await
    .is_ok()
}

/// Creates a bare repository at `dest`, via `scratch` (a directory on the same filesystem).
/// Fails if `dest` exists.
pub async fn init_bare(dest: &Path, scratch: &Path, default_branch: &str) -> Result<(), GitError> {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp: PathBuf = scratch.join(format!("init-{}-{name}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    let tmp_s = tmp.to_string_lossy().into_owned();
    // An empty template: no sample hooks, no description file.
    // The files ref backend, whatever git's default: `has_refs` reads refs from disk.
    run(
        None,
        &[
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--ref-format=files",
            "-b",
            default_branch,
            &tmp_s,
        ],
        &[],
        None,
    )
    .await?;
    for (k, v) in [
        // Refuse corrupt or malicious objects on push.
        ("receive.fsckObjects", "true"),
        // Keep a reflog of every ref update (the ref history of HAL-1491 and restores).
        ("core.logAllRefUpdates", "always"),
    ] {
        run(Some(&tmp), &["config", k, v], &[], None).await?;
    }
    // Marks the directory as not yet recorded: removed once its row exists (see
    // `repos::create`), so the orphan sweep only ever deletes directories it can prove were
    // abandoned mid-creation.
    tokio::fs::write(tmp.join(CREATING_MARKER), b"").await?;
    if tokio::fs::try_exists(dest).await? {
        let _ = tokio::fs::remove_dir_all(&tmp).await;
        return Err(GitError::Spawn(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already exists", dest.display()),
        )));
    }
    if let Err(e) = tokio::fs::rename(&tmp, dest).await {
        let _ = tokio::fs::remove_dir_all(&tmp).await;
        return Err(e.into());
    }
    Ok(())
}

/// A file in a repository directory whose row has not been written yet.
pub const CREATING_MARKER: &str = "lorx-creating";

/// Who a server-made commit is by.
pub struct Identity<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

/// Commits a single file as the first commit of `branch` in an empty bare repository.
pub async fn initial_commit(
    repo: &Path,
    branch: &str,
    path: &str,
    content: &[u8],
    message: &str,
    author: &Identity<'_>,
) -> Result<String, GitError> {
    let blob = run(
        Some(repo),
        &["hash-object", "-w", "--stdin"],
        &[],
        Some(content),
    )
    .await?;
    let tree = run(
        Some(repo),
        &["mktree"],
        &[],
        Some(format!("100644 blob {blob}\t{path}\n").as_bytes()),
    )
    .await?;
    let envs = [
        ("GIT_AUTHOR_NAME", author.name),
        ("GIT_AUTHOR_EMAIL", author.email),
        ("GIT_COMMITTER_NAME", author.name),
        ("GIT_COMMITTER_EMAIL", author.email),
    ];
    let commit = run(
        Some(repo),
        &["commit-tree", &tree, "-m", message],
        &envs,
        None,
    )
    .await?;
    // The empty old value makes this create-only: it fails if the branch appeared meanwhile.
    run(
        Some(repo),
        &[
            "update-ref",
            "-m",
            "initial commit",
            &format!("refs/heads/{branch}"),
            &commit,
            "",
        ],
        &[],
        None,
    )
    .await?;
    Ok(commit)
}

/// Whether the repository has any ref (something was pushed), read from disk without starting
/// git: a loose ref file under `refs/`, or a line in `packed-refs`.
pub async fn has_refs(repo: &Path) -> std::io::Result<bool> {
    match tokio::fs::read_to_string(repo.join("packed-refs")).await {
        Ok(s)
            if s.lines()
                .any(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('^')) =>
        {
            return Ok(true);
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut dirs = vec![repo.join("refs")];
    while let Some(dir) = dirs.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        while let Some(entry) = entries.next_entry().await? {
            let kind = entry.file_type().await?;
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_broken_repository_never_resolves_to_an_enclosing_checkout() {
        let root = tempfile::tempdir().unwrap();
        // An enclosing checkout, with a "repository" inside it that is not one.
        run(
            None,
            &["init", "--quiet", root.path().to_str().unwrap()],
            &[],
            None,
        )
        .await
        .unwrap();
        let broken = root.path().join("data/repos/X.git");
        std::fs::create_dir_all(&broken).unwrap();
        let err = run(Some(&broken), &["rev-parse", "--git-dir"], &[], None).await;
        assert!(err.is_err(), "resolved to {:?}", err.ok());
        assert!(!has_refs(&broken).await.unwrap());
    }

    #[tokio::test]
    async fn branch_names() {
        for good in ["main", "trunk", "feature/login", "release-1.2"] {
            assert!(valid_branch_name(good).await, "{good}");
        }
        for bad in [
            "",
            "@",
            "HEAD",
            "-x",
            "refs/heads/x",
            "a..b",
            "x.lock",
            "naïve",
            "has space",
            "a~1",
        ] {
            assert!(!valid_branch_name(bad).await, "{bad}");
        }
    }
}
