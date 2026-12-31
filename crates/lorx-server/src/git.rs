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
    time::Duration,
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
    #[error("git {args} timed out")]
    Timeout { args: String },
}

/// How long a fetch may run before the subprocess is killed. A hung remote must not
/// stall webhook processing for every linked repository.
fn fetch_timeout() -> Duration {
    if cfg!(test) {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(120)
    }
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

/// The result of merging two commits without a working tree (`git merge-tree --write-tree`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeTree {
    /// The merged tree; with conflict markers in the files that conflict.
    pub tree: String,
    /// The files that conflict, in path order.
    pub conflicts: Vec<Conflict>,
}

/// One conflicting file: the blob and mode of each side that has it (stages 1, 2, 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    /// The path is not valid UTF-8 (`path` shows it with replacement characters): it cannot
    /// be resolved through the API, only locally.
    pub path_mangled: bool,
    pub base: Option<(String, String)>,
    pub ours: Option<(String, String)>,
    pub theirs: Option<(String, String)>,
}

impl Conflict {
    /// The mode to keep: the head's, else the base branch's, else the merge base's.
    pub fn mode(&self) -> &str {
        self.ours
            .as_ref()
            .or(self.theirs.as_ref())
            .or(self.base.as_ref())
            .map_or("100644", |(m, _)| m.as_str())
    }
}

/// A directory new objects go to instead of the repository's, the repository's own objects
/// still readable: for work that only needs to look (whether a request merges, what
/// conflicts), so it leaves nothing behind. Removed when dropped.
pub struct Quarantine {
    dir: tempfile::TempDir,
    alternates: String,
}

impl Quarantine {
    pub fn new(repo: &Path, scratch: &Path) -> std::io::Result<Self> {
        Ok(Self {
            dir: tempfile::Builder::new()
                .prefix("objects.")
                .tempdir_in(scratch)?,
            alternates: repo.join("objects").to_string_lossy().into_owned(),
        })
    }

    fn env(&self) -> [(&'static str, String); 2] {
        [
            (
                "GIT_OBJECT_DIRECTORY",
                self.dir.path().to_string_lossy().into_owned(),
            ),
            ("GIT_ALTERNATE_OBJECT_DIRECTORIES", self.alternates.clone()),
        ]
    }
}

/// Merges `theirs` into `ours` as git would (`git merge-tree --write-tree`), with no working
/// tree: the merged tree, and which files conflict. With a quarantine, the objects it writes
/// go there and vanish with it.
pub async fn merge_tree(
    dir: &Path,
    ours: &str,
    theirs: &str,
    quarantine: Option<&Quarantine>,
) -> Result<MergeTree, GitError> {
    merge_tree_from(dir, None, ours, theirs, quarantine).await
}

/// As [`merge_tree`], from `merge_base` instead of the one git would find: with the merge's
/// result as the base and the tree before it as `theirs`, a revert.
pub async fn merge_tree_from(
    dir: &Path,
    merge_base: Option<&str>,
    ours: &str,
    theirs: &str,
    quarantine: Option<&Quarantine>,
) -> Result<MergeTree, GitError> {
    let mut c = command(Some(dir));
    // diff3 markers: a conflicted file shows the merge base's lines too, for resolving.
    c.args([
        "-c",
        "merge.conflictStyle=diff3",
        "merge-tree",
        "--write-tree",
        "-z",
        "--no-messages",
    ]);
    if let Some(b) = merge_base {
        c.arg(format!("--merge-base={b}"));
    }
    c.args(["--", ours, theirs])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(q) = quarantine {
        for (k, v) in q.env() {
            c.env(k, v);
        }
    }
    let out = c.output().await?;
    // 0: clean; 1: conflicts; anything else: git could not merge at all.
    if !matches!(out.status.code(), Some(0) | Some(1)) {
        return Err(GitError::Failed {
            args: format!("merge-tree {ours} {theirs}"),
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    // With -z: "<tree>\0", then per conflicted stage "<mode> <oid> <stage>\t<path>\0".
    let mut parts = out.stdout.split(|b| *b == 0).filter(|p| !p.is_empty());
    let tree = parts
        .next()
        .map(|t| String::from_utf8_lossy(t).trim().to_owned())
        .unwrap_or_default();
    let mut by_path: std::collections::BTreeMap<Vec<u8>, Conflict> = Default::default();
    for p in parts {
        let Some(tab) = p.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let (meta, raw_path) = (&p[..tab], &p[tab + 1..]);
        let meta = String::from_utf8_lossy(meta);
        let mut m = meta.split_whitespace();
        let (Some(mode), Some(oid), Some(stage)) = (m.next(), m.next(), m.next()) else {
            continue;
        };
        let entry = by_path
            .entry(raw_path.to_vec())
            .or_insert_with(|| Conflict {
                path: String::from_utf8_lossy(raw_path).into_owned(),
                path_mangled: std::str::from_utf8(raw_path).is_err(),
                base: None,
                ours: None,
                theirs: None,
            });
        let side = Some((mode.to_owned(), oid.to_owned()));
        match stage {
            "1" => entry.base = side,
            "2" => entry.ours = side,
            "3" => entry.theirs = side,
            _ => {}
        }
    }
    Ok(MergeTree {
        tree,
        conflicts: by_path.into_values().collect(),
    })
}

/// A blob's bytes, by object name (`<tree>:<path>` too), reading a quarantine's objects as
/// well when given.
pub async fn blob_bytes(
    dir: &Path,
    spec: &str,
    quarantine: Option<&Quarantine>,
) -> Result<Vec<u8>, GitError> {
    let mut c = command(Some(dir));
    c.args(["cat-file", "blob", spec])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(q) = quarantine {
        for (k, v) in q.env() {
            c.env(k, v);
        }
    }
    let out = c.output().await?;
    if !out.status.success() {
        return Err(GitError::Failed {
            args: format!("cat-file blob {spec}"),
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    Ok(out.stdout)
}

/// Points `name` at `new` only if it points at `old` now (all zeros: only if it does not
/// exist): git checks and moves it in one step, so a concurrent push wins.
pub async fn update_ref_if(dir: &Path, name: &str, new: &str, old: &str) -> Result<(), GitError> {
    run(Some(dir), &["update-ref", name, new, old], &[], None)
        .await
        .map(|_| ())
}

/// Whether `ancestor` is `of` or in its history.
pub async fn is_ancestor(dir: &Path, ancestor: &str, of: &str) -> Result<bool, GitError> {
    let mut c = command(Some(dir));
    c.args(["merge-base", "--is-ancestor", ancestor, of])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let out = c.output().await?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(GitError::Failed {
            args: format!("merge-base --is-ancestor {ancestor} {of}"),
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        }),
    }
}

/// Stores `data` as a blob. Its id.
pub async fn write_blob(dir: &Path, data: &[u8]) -> Result<String, GitError> {
    run(
        Some(dir),
        &["hash-object", "-w", "-t", "blob", "--stdin"],
        &[],
        Some(data),
    )
    .await
}

/// `tree` with some files replaced: `(path, mode, blob)` each. Built in a throwaway index, so
/// nothing but objects is written.
pub async fn replace_in_tree(
    dir: &Path,
    scratch: &Path,
    tree: &str,
    files: &[(String, String, String)],
) -> Result<String, GitError> {
    let index = scratch.join(format!(
        "index.{}.{}",
        std::process::id(),
        hex::encode(rand::random::<[u8; 8]>())
    ));
    let index_s = index.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", index_s.as_str())];
    let result = async {
        run(Some(dir), &["read-tree", tree], &env, None).await?;
        let mut input = String::new();
        for (path, mode, blob) in files {
            input.push_str(&format!("{mode} {blob}\t{path}\0"));
        }
        run(
            Some(dir),
            &["update-index", "-z", "--index-info"],
            &env,
            Some(input.as_bytes()),
        )
        .await?;
        run(Some(dir), &["write-tree"], &env, None).await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    result
}

/// Who a commit names as its author and committer.
pub struct Ident<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

/// Writes a commit of `tree` with these parents. Its id.
pub async fn commit_tree(
    dir: &Path,
    tree: &str,
    parents: &[&str],
    message: &str,
    who: &Ident<'_>,
) -> Result<String, GitError> {
    commit_tree_as(dir, tree, parents, message, who, who).await
}

/// Writes a commit of `tree` with these parents, its author and committer given apart (a
/// squash keeps the change's author; the one merging commits it). Its id.
pub async fn commit_tree_as(
    dir: &Path,
    tree: &str,
    parents: &[&str],
    message: &str,
    author: &Ident<'_>,
    committer: &Ident<'_>,
) -> Result<String, GitError> {
    let mut args = vec!["commit-tree", tree];
    for p in parents {
        args.push("-p");
        args.push(p);
    }
    run(
        Some(dir),
        &args,
        &[
            ("GIT_AUTHOR_NAME", author.name),
            ("GIT_AUTHOR_EMAIL", author.email),
            ("GIT_COMMITTER_NAME", committer.name),
            ("GIT_COMMITTER_EMAIL", committer.email),
        ],
        Some(message.as_bytes()),
    )
    .await
}

/// Replays the commits of `upstream..head` onto `onto` (`git replay`, no working tree): each
/// keeps its author, `committer` commits it. The new tip, or `None` when a commit does not
/// apply cleanly.
pub async fn replay(
    dir: &Path,
    onto: &str,
    upstream: &str,
    head: &str,
    committer: &Ident<'_>,
) -> Result<Option<String>, GitError> {
    let mut c = command(Some(dir));
    // `--ref` only names the result; with `print` nothing is moved.
    c.args([
        "replay",
        "--ref=refs/lorx/replay",
        "--ref-action=print",
        &format!("--onto={onto}"),
        &format!("{upstream}..{head}"),
    ])
    .env("GIT_COMMITTER_NAME", committer.name)
    .env("GIT_COMMITTER_EMAIL", committer.email)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let out = c.output().await?;
    match out.status.code() {
        Some(0) => {}
        // A conflict.
        Some(1) => return Ok(None),
        _ => {
            return Err(GitError::Failed {
                args: format!("replay --onto={onto} {upstream}..{head}"),
                status: out.status.to_string(),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }
    }
    // "update refs/lorx/replay <new> <old>"
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout
        .lines()
        .find_map(|l| l.strip_prefix("update refs/lorx/replay "))
        .and_then(|rest| rest.split_whitespace().next())
        .map(str::to_owned))
}

/// The best common ancestor of `a` and `b`, or `None` if they share no history.
pub async fn merge_base(dir: &Path, a: &str, b: &str) -> Result<Option<String>, GitError> {
    let out = command(Some(dir))
        .args(["merge-base", a, b])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await?;
    match out.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())),
        // No common ancestor.
        Some(1) if out.stderr.is_empty() => Ok(None),
        _ => Err(GitError::Failed {
            args: format!("merge-base {a} {b}"),
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        }),
    }
}

/// Whether `upstream..head` holds a merge commit (which `git replay` cannot replay).
pub async fn has_merge_commits(dir: &Path, upstream: &str, head: &str) -> Result<bool, GitError> {
    let out = run(
        Some(dir),
        &[
            "rev-list",
            "--merges",
            "--max-count=1",
            &format!("{upstream}..{head}"),
        ],
        &[],
        None,
    )
    .await?;
    Ok(!out.trim().is_empty())
}

/// Fetches `refspec` from `url` into the bare repository at `dir`. `token`, when given, is
/// sent as a bearer credential and never written to the remote URL.
pub async fn fetch(
    dir: &Path,
    url: &str,
    refspec: &str,
    token: Option<&str>,
) -> Result<(), GitError> {
    let mut args: Vec<String> = Vec::new();
    if url.starts_with("file://") {
        args.push("-c".into());
        args.push("protocol.file.allow=always".into());
    }
    args.extend([
        "fetch".into(),
        "--quiet".into(),
        "--no-tags".into(),
        url.into(),
        refspec.into(),
    ]);
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    // The token goes in the environment, not argv: git errors log the command line.
    let fetch = async {
        if let Some(token) = token {
            let header = format!("AUTHORIZATION: bearer {token}");
            run(
                Some(dir),
                &args_ref,
                &[
                    ("GIT_CONFIG_COUNT", "1"),
                    ("GIT_CONFIG_KEY_0", "http.extraHeader"),
                    ("GIT_CONFIG_VALUE_0", &header),
                ],
                None,
            )
            .await
        } else {
            run(Some(dir), &args_ref, &[], None).await
        }
    };
    match tokio::time::timeout(fetch_timeout(), fetch).await {
        Ok(result) => {
            result?;
        }
        Err(_) => {
            return Err(GitError::Timeout {
                args: args.join(" "),
            });
        }
    }
    Ok(())
}

/// What `spec` names (`<commit>^{tree}` and the like).
pub async fn rev_parse(dir: &Path, spec: &str) -> Result<String, GitError> {
    Ok(run(
        Some(dir),
        &["rev-parse", "--verify", "--end-of-options", spec],
        &[],
        None,
    )
    .await?
    .trim()
    .to_owned())
}

/// The paths that differ between two commits (renames count as both paths).
pub async fn changed_paths(dir: &Path, from: &str, to: &str) -> Result<Vec<String>, GitError> {
    let out = run(
        Some(dir),
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            "--end-of-options",
            from,
            to,
        ],
        &[],
        None,
    )
    .await?;
    Ok(out
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The first line of each commit's message, by full sha, in one call. Commits that are not there
/// (or not commits) are left out.
pub async fn subjects(
    dir: &Path,
    commits: &[String],
) -> Result<std::collections::HashMap<String, String>, GitError> {
    let input: String = commits
        .iter()
        .filter(|c| c.len() >= 40 && c.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|c| format!("{c}\n"))
        .collect();
    if input.is_empty() {
        return Ok(Default::default());
    }
    let out = run(
        Some(dir),
        &[
            "log",
            "--no-walk=unsorted",
            "--ignore-missing",
            "--format=%H%x00%s",
            "--stdin",
        ],
        &[],
        Some(input.as_bytes()),
    )
    .await?;
    Ok(out
        .lines()
        .filter_map(|l| l.split_once('\0'))
        .map(|(sha, subject)| (sha.to_owned(), subject.to_owned()))
        .collect())
}

/// The names of the files directly in `path` at a commit (none when it is not there).
pub async fn list_dir(dir: &Path, commit: &str, path: &str) -> Result<Vec<String>, GitError> {
    let spec = format!("{commit}:{path}");
    match run(
        Some(dir),
        &["ls-tree", "--name-only", "-z", &spec],
        &[],
        None,
    )
    .await
    {
        Ok(out) => Ok(out
            .split('\0')
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect()),
        Err(GitError::Failed { stderr, .. })
            if stderr.contains("Not a valid object name")
                || stderr.contains("not a tree object") =>
        {
            Ok(Vec::new())
        }
        Err(e) => Err(e),
    }
}

/// A file's contents at a commit, exactly as stored (not trimmed: a workflow's problems carry
/// line numbers), if it is there.
pub async fn file_at(dir: &Path, commit: &str, path: &str) -> Result<Option<String>, GitError> {
    let spec = format!("{commit}:{path}");
    let args = ["cat-file", "blob", spec.as_str()];
    let out = command(Some(dir))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await?;
    if out.status.success() {
        return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("does not exist")
        || stderr.contains("Not a valid object name")
        || stderr.contains("bad file")
    {
        return Ok(None);
    }
    Err(GitError::Failed {
        args: args.join(" "),
        status: out.status.to_string(),
        stderr: stderr.trim().to_owned(),
    })
}

/// What stands at a path in a commit's tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// `100644`, `100755`, `120000` (a symlink), `040000` (a directory) or `160000` (a submodule).
    pub mode: String,
    /// `blob`, `tree` or `commit`.
    pub kind: String,
    pub oid: String,
}

/// The entry at `path` in `commit`'s tree (a directory is one `tree` entry), if anything is
/// there. The path is matched literally, never as a pattern.
pub async fn entry_at(dir: &Path, commit: &str, path: &str) -> Result<Option<TreeEntry>, GitError> {
    let out = run(
        Some(dir),
        &["ls-tree", "-z", "--full-tree", commit, "--", path],
        &[("GIT_LITERAL_PATHSPECS", "1")],
        None,
    )
    .await?;
    for record in out.split('\0') {
        let Some((meta, name)) = record.split_once('\t') else {
            continue;
        };
        if name != path {
            continue;
        }
        let mut parts = meta.split(' ');
        if let (Some(mode), Some(kind), Some(oid)) = (parts.next(), parts.next(), parts.next()) {
            return Ok(Some(TreeEntry {
                mode: mode.to_owned(),
                kind: kind.to_owned(),
                oid: oid.to_owned(),
            }));
        }
    }
    Ok(None)
}

/// Deletes `name` only if it points at `old` now.
pub async fn delete_ref_if(dir: &Path, name: &str, old: &str) -> Result<(), GitError> {
    run(Some(dir), &["update-ref", "-d", name, old], &[], None)
        .await
        .map(|_| ())
}

/// Whether `sha` is on a branch or tag: the tip of one, or in its history. A commit reachable
/// only from other refs (`refs/imported/*`, a change request's own refs, a fork pull request)
/// is not. `refs/github/heads/` is trusted GitHub branch provenance from a verified push or a
/// same-repository pull request.
pub async fn on_branch_or_tag(dir: &Path, sha: &str) -> Result<bool, GitError> {
    // Most runs are at a branch's tip: one cheap read answers them without walking history.
    let tips = run(
        Some(dir),
        &[
            "for-each-ref",
            "--format=%(objectname) %(*objectname)",
            "refs/heads/",
            "refs/tags/",
            "refs/github/heads/",
        ],
        &[],
        None,
    )
    .await?;
    if tips.split_whitespace().any(|oid| oid == sha) {
        return Ok(true);
    }
    let out = run(
        Some(dir),
        &[
            "for-each-ref",
            "--count=1",
            "--format=%(refname)",
            "--contains",
            sha,
            "refs/heads/",
            "refs/tags/",
            "refs/github/heads/",
        ],
        &[],
        None,
    )
    .await?;
    Ok(!out.trim().is_empty())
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

    /// HAL-2364: a branch's tip, a commit in its history and a tagged one are on a branch or
    /// tag; one reachable from nothing else isn't; one git doesn't have is an error.
    #[tokio::test]
    async fn commits_on_a_branch_or_tag() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(d)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        git(&["init", "-qb", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "one"]);
        let one = git(&["rev-parse", "HEAD"]);
        git(&["commit", "-q", "--allow-empty", "-m", "two"]);
        let two = git(&["rev-parse", "HEAD"]);
        git(&["switch", "-qc", "side"]);
        git(&["commit", "-q", "--allow-empty", "-m", "side"]);
        let side = git(&["rev-parse", "HEAD"]);
        git(&["switch", "-q", "main"]);
        git(&["update-ref", "refs/imported/pull/1/head", &side]);
        git(&["update-ref", "refs/github/pull/1/head", &side]);
        git(&["branch", "-qD", "side"]);
        // The server keeps repositories bare: it reads the git directory itself.
        let gd = d.join(".git");
        assert!(on_branch_or_tag(&gd, &two).await.unwrap(), "a tip");
        assert!(on_branch_or_tag(&gd, &one).await.unwrap(), "in history");
        assert!(
            !on_branch_or_tag(&gd, &side).await.unwrap(),
            "only an imported or fork pull-request ref has it"
        );
        git(&["update-ref", "refs/github/heads/feature", &side]);
        assert!(
            on_branch_or_tag(&gd, &side).await.unwrap(),
            "verified GitHub branch provenance"
        );
        git(&["tag", "-a", "v1", "-m", "v1", &side]);
        assert!(
            on_branch_or_tag(&gd, &side).await.unwrap(),
            "an annotated tag's commit"
        );
        assert!(
            on_branch_or_tag(&gd, "0123456789abcdef0123456789abcdef01234567")
                .await
                .is_err(),
            "a commit git doesn't have"
        );
    }

    #[tokio::test]
    async fn fetch_times_out_when_the_remote_does_not_answer() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                std::mem::forget(stream);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("repo.git");
        let status = std::process::Command::new("git")
            .args(["init", "-q", "--bare", bare.to_str().unwrap()])
            .status()
            .unwrap();
        assert!(status.success());
        let err = fetch(
            &bare,
            &format!("http://{addr}/acme/app.git"),
            "HEAD",
            Some("token"),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, GitError::Timeout { .. }),
            "expected timeout, got {err}"
        );
        let err = fetch(&bare, &format!("http://{addr}/acme/app.git"), "HEAD", None)
            .await
            .unwrap_err();
        assert!(
            matches!(err, GitError::Timeout { .. }),
            "expected unauthenticated timeout, got {err}"
        );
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
