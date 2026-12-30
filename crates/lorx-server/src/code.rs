//! Reading a repository's code (HAL-1492): refs, trees, files, history, diffs, compare and
//! blame, in-process with gix. Every function here is synchronous and meant to run on a
//! blocking thread (`tokio::task::spawn_blocking`); the API layer (`api::code`) does the
//! permission checks, caching and HTTP.
//!
//! Semantics, where git offers a choice:
//! - A ref is a branch, a tag, a full ref name or a commit sha (7 hex characters or more,
//!   unique). Nothing else: no `HEAD~2`, `a..b` or `@{1}` revision syntax reaches gix.
//! - "The last commit that touched a path" follows first parents, as `git log --first-parent`
//!   does: on a merge, the change is the merge's.
//! - A commit's diff is against its first parent (the empty tree for a root commit), with
//!   rename detection, and hunks carry 3 lines of context, like `git show`.
//! - Compare is three-dot, like a change request: the diff from the merge base to `head`.

use std::collections::{HashMap, HashSet};

use gix::{
    ObjectId, Repository,
    bstr::{BStr, ByteSlice},
    diff::blob::{Algorithm, Diff, InternedInput},
    objs::tree::EntryKind,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Files larger than this are not returned inline (the raw endpoint still serves them).
pub const MAX_INLINE_BYTES: u64 = 1024 * 1024;
/// A README larger than this is not included in a tree listing.
pub const MAX_README_BYTES: u64 = 256 * 1024;
/// Diff lines returned inline for one commit or compare; beyond it, files carry stats only.
pub const MAX_INLINE_DIFF_LINES: usize = 3000;
/// A file whose diff is longer than this is summarised, not shown (like GitHub's "large diff").
pub const MAX_FILE_DIFF_LINES: usize = 20_000;
/// Commits walked to attribute a directory's entries to their last commit.
const MAX_WALK: usize = 50_000;
const CONTEXT: u32 = 3;

#[derive(Debug, Clone, thiserror::Error)]
pub enum CodeError {
    #[error("no such branch, tag or commit")]
    RefNotFound,
    #[error("no such path at this commit")]
    PathNotFound,
    #[error("the repository has no commits yet")]
    Empty,
    #[error("this would take too long to work out")]
    TooExpensive,
    #[error("the file is too large for this")]
    TooLarge,
    #[error("git: {0}")]
    Git(String),
}

fn git_err(e: impl std::fmt::Display) -> CodeError {
    CodeError::Git(e.to_string())
}

type Result<T> = std::result::Result<T, CodeError>;

/// The work one request may do: a deadline, and a flag the API sets when the request is gone
/// (the client left, or the request timed out). A blocking thread is not cancelled by dropping
/// the future that spawned it, so every loop here asks [`budget::check`] and stops early.
pub mod budget {
    use std::{
        cell::RefCell,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Instant,
    };

    #[derive(Clone)]
    pub struct Budget {
        pub deadline: Instant,
        pub cancelled: Arc<AtomicBool>,
    }

    thread_local! {
        static CURRENT: RefCell<Option<Budget>> = const { RefCell::new(None) };
    }

    /// Runs `f` under `b` on this thread.
    pub fn with<T>(b: Budget, f: impl FnOnce() -> T) -> T {
        CURRENT.with(|c| *c.borrow_mut() = Some(b));
        let out = f();
        CURRENT.with(|c| *c.borrow_mut() = None);
        out
    }

    /// Err once the deadline has passed or the request is gone.
    pub fn check() -> Result<(), super::CodeError> {
        CURRENT.with(|c| match &*c.borrow() {
            Some(b) if b.cancelled.load(Ordering::Relaxed) || Instant::now() > b.deadline => {
                Err(super::CodeError::TooExpensive)
            }
            _ => Ok(()),
        })
    }
}

/// Opens a bare repository with no system, global or environment configuration.
pub fn open(path: &std::path::Path) -> Result<Repository> {
    let mut repo = gix::open_opts(path, gix::open::Options::isolated()).map_err(git_err)?;
    repo.object_cache_size_if_unset(16 * 1024 * 1024);
    Ok(repo)
}

// ---- output types ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub email: String,
    /// RFC 3339, in UTC.
    pub at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct CommitOut {
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    /// The first line of the message.
    pub summary: String,
    /// The rest of the message, after the blank line.
    pub body: String,
    pub author: Signature,
    pub committer: Signature,
    /// The commit's signature and whether it is verified (`null` when unsigned).
    pub signature: Option<crate::signatures::SignatureOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct RefOut {
    /// `main`, `feature/login`, `v1.2.0`
    pub name: String,
    /// `branch` or `tag`
    pub kind: String,
    /// The commit it points at (a tag is peeled to its commit).
    pub sha: String,
    pub default: bool,
    /// A branch rule applies to it.
    pub protected: bool,
    pub committed_at: Option<chrono::DateTime<chrono::Utc>>,
    /// An annotated tag's own signature (`null` for branches, lightweight and unsigned tags).
    pub signature: Option<crate::signatures::SignatureOut>,
    /// Who wrote the commit it points at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Commits it has that the default branch does not, when `divergence` was asked for. Counted
    /// for the first 50 branches, so absent means not counted, never zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u64>,
    /// Commits the default branch has that it does not (see `ahead`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    /// `dir`, `file`, `symlink` or `submodule`
    pub kind: String,
    pub executable: bool,
    /// Bytes, for files and symlinks.
    pub size: Option<u64>,
    pub sha: String,
    /// The last commit that changed this entry (first-parent history).
    pub last_commit: Option<LastCommit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct LastCommit {
    pub sha: String,
    pub summary: String,
    pub author: String,
    pub at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct Readme {
    pub path: String,
    /// The README's text; absent when it can't be shown (see `unshown`).
    pub text: Option<String>,
    /// Why the text is absent: `too_large`, `binary` or `symlink`. The README is still there, and a page
    /// links to it rather than saying there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unshown: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct BlobOut {
    pub path: String,
    pub sha: String,
    pub size: u64,
    pub binary: bool,
    /// Over `MAX_INLINE_BYTES`: `text` is left out; fetch the raw file.
    pub truncated: bool,
    pub lines: Option<u64>,
    pub language: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct DiffLine {
    /// `ctx`, `add` or `del`
    pub kind: String,
    /// Line number in the old file (context and deletions).
    pub old: Option<u32>,
    /// Line number in the new file (context and additions).
    pub new: Option<u32>,
    /// The line's text, without its line ending (a carriage return before it is kept).
    pub text: String,
    /// The file ends here without a newline (git's "\\ No newline at end of file").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_newline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct DiffHunk {
    /// `@@ -a,b +c,d @@`
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub old_path: Option<String>,
    /// `added`, `modified`, `deleted` or `renamed`
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    /// Too large to diff (over 1 MB on either side): no line counts, no hunks.
    #[serde(default)]
    pub large: bool,
    /// The file's hunks were left out: the diff ran past the inline limit, or the file's own
    /// diff is too long to show. Fetch them with `?file=`.
    pub hunks_omitted: bool,
    pub hunks: Vec<DiffHunk>,
}

// ---- refs ------------------------------------------------------------------------------------

/// Whether `r` is safe to resolve: a ref name or a hex sha, never revision syntax.
fn plain_ref(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= 255
        && !r.starts_with('-')
        && !r.contains("..")
        && !r.contains("@{")
        && !r.bytes().any(|b| {
            b.is_ascii_control()
                || matches!(b, b' ' | b'~' | b'^' | b':' | b'?' | b'*' | b'[' | b'\\')
        })
}

fn is_hex_sha(r: &str) -> bool {
    (7..=64).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The commit `r` names (the default branch when `r` is None).
pub fn resolve(repo: &Repository, default_branch: &str, r: Option<&str>) -> Result<ObjectId> {
    let r = r.filter(|s| !s.is_empty()).unwrap_or(default_branch);
    // refs/lorx/ is Lorx's own (kept history, hidden from git clients too).
    if !plain_ref(r) || r.starts_with("refs/lorx/") {
        return Err(CodeError::RefNotFound);
    }
    // A full sha names an object, whatever branch happens to be called the same.
    if matches!(r.len(), 40 | 64) && is_hex_sha(r) {
        let id = ObjectId::from_hex(r.as_bytes()).map_err(|_| CodeError::RefNotFound)?;
        let obj = repo.find_object(id).map_err(|_| CodeError::RefNotFound)?;
        return Ok(obj
            .peel_to_kind(gix::object::Kind::Commit)
            .map_err(|_| CodeError::RefNotFound)?
            .id);
    }
    let candidates: Vec<String> = if r.starts_with("refs/") {
        vec![r.to_owned()]
    } else {
        vec![format!("refs/heads/{r}"), format!("refs/tags/{r}")]
    };
    for name in candidates {
        if let Ok(Some(mut reference)) = repo.try_find_reference(name.as_str()) {
            let id = reference
                .peel_to_commit()
                .map_err(|_| CodeError::RefNotFound)?
                .id;
            return Ok(id);
        }
    }
    if is_hex_sha(r) {
        let id = repo
            .rev_parse_single(r)
            .map_err(|_| CodeError::RefNotFound)?;
        let commit = id
            .object()
            .map_err(|_| CodeError::RefNotFound)?
            .peel_to_kind(gix::object::Kind::Commit)
            .map_err(|_| CodeError::RefNotFound)?;
        return Ok(commit.id);
    }
    // No branch at all: nothing was ever pushed (refs/lorx/ history does not count).
    if r == default_branch
        && repo
            .references()
            .map(|p| {
                p.local_branches()
                    .map(|mut i| i.next().is_none())
                    .unwrap_or(true)
            })
            .unwrap_or(true)
    {
        return Err(CodeError::Empty);
    }
    Err(CodeError::RefNotFound)
}

fn signature(sig: gix::actor::SignatureRef<'_>) -> Signature {
    let seconds = sig.time().map(|t| t.seconds).unwrap_or(0);
    Signature {
        name: sig.name.to_str_lossy().into_owned(),
        email: sig.email.to_str_lossy().into_owned(),
        at: chrono::DateTime::from_timestamp(seconds, 0).unwrap_or_default(),
    }
}

pub fn commit_out(repo: &Repository, id: ObjectId) -> Result<CommitOut> {
    let mut out = commit_basic(repo, id)?;
    let commit = repo.find_commit(id).map_err(git_err)?;
    if let Some((sig, signed)) = commit.signature().map_err(git_err)? {
        out.signature = Some(crate::signatures::check(
            sig.as_ref(),
            signed.to_bstring().as_ref(),
            &out.committer.email,
        ));
    }
    Ok(out)
}

/// A commit without its signature checked: for listings that show only a summary.
fn commit_basic(repo: &Repository, id: ObjectId) -> Result<CommitOut> {
    let commit = repo.find_commit(id).map_err(git_err)?;
    let decoded = commit.decode().map_err(git_err)?;
    let message = decoded.message.to_str_lossy();
    // Like git's %s: the first paragraph, its lines joined.
    let trimmed = message.trim_start_matches('\n');
    let (first, rest) = match trimmed.split_once("\n\n") {
        Some((a, b)) => (a, b),
        None => (trimmed, ""),
    };
    let summary = first.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    let body = rest.trim().to_owned();
    let sha = id.to_string();
    Ok(CommitOut {
        short_sha: sha[..7].to_owned(),
        sha,
        parents: decoded.parents().map(|p| p.to_string()).collect(),
        summary,
        body,
        author: signature(commit.author().map_err(git_err)?),
        committer: signature(commit.committer().map_err(git_err)?),
        signature: None,
    })
}

/// Branches or tags, by name. `protected` marks branches a rule matches.
pub fn refs(
    repo: &Repository,
    kind: &str,
    q: Option<&str>,
    default_branch: &str,
    protected: impl Fn(&str) -> bool,
) -> Result<Vec<RefOut>> {
    let platform = repo.references().map_err(git_err)?;
    let (iter, prefix) = if kind == "tag" {
        (platform.tags().map_err(git_err)?, "refs/tags/")
    } else {
        (platform.local_branches().map_err(git_err)?, "refs/heads/")
    };
    let q = q.map(str::to_lowercase);
    let mut out = Vec::new();
    for reference in iter {
        budget::check()?;
        let Ok(mut reference) = reference else {
            continue;
        };
        let full = reference.name().as_bstr().to_str_lossy().into_owned();
        let name = full.strip_prefix(prefix).unwrap_or(&full).to_owned();
        if q.as_deref()
            .is_some_and(|q| !name.to_lowercase().contains(q))
        {
            continue;
        }
        let tag_signature = if kind == "tag" {
            tag_signature(repo, &reference)
        } else {
            None
        };
        let Ok(commit) = reference.peel_to_commit() else {
            continue;
        };
        let committed_at = commit
            .time()
            .ok()
            .and_then(|t| chrono::DateTime::from_timestamp(t.seconds, 0));
        out.push(RefOut {
            default: kind != "tag" && name == default_branch,
            protected: kind != "tag" && protected(&name),
            sha: commit.id.to_string(),
            kind: if kind == "tag" { "tag" } else { "branch" }.into(),
            name,
            committed_at,
            signature: tag_signature,
            author: commit
                .author()
                .ok()
                .map(|a| a.name.to_str_lossy().into_owned()),
            ahead: None,
            behind: None,
        });
    }
    // The default branch first, then the most recently committed.
    out.sort_by(|a, b| {
        b.default
            .cmp(&a.default)
            .then(b.committed_at.cmp(&a.committed_at))
            .then(a.name.cmp(&b.name))
    });
    Ok(out)
}

/// Tag objects never change, so neither does what their signatures say: remembered by object
/// id, so listing a repository's tags does not verify every signature on every request.
/// Bounded; forgotten wholesale when full.
static TAG_SIGNATURES: std::sync::LazyLock<
    std::sync::Mutex<HashMap<ObjectId, Option<crate::signatures::SignatureOut>>>,
> = std::sync::LazyLock::new(Default::default);
const TAG_SIGNATURES_MAX: usize = 50_000;

/// An annotated tag's signature, checked against the tagger's address.
fn tag_signature(
    repo: &Repository,
    reference: &gix::Reference<'_>,
) -> Option<crate::signatures::SignatureOut> {
    let id = reference.target().try_id()?.to_owned();
    if let Some(known) = TAG_SIGNATURES.lock().expect("tag signatures").get(&id) {
        return known.clone();
    }
    let checked = check_tag_signature(repo, id);
    let mut cache = TAG_SIGNATURES.lock().expect("tag signatures");
    if cache.len() >= TAG_SIGNATURES_MAX {
        cache.clear();
    }
    cache.insert(id, checked.clone());
    checked
}

fn check_tag_signature(repo: &Repository, id: ObjectId) -> Option<crate::signatures::SignatureOut> {
    let object = repo.find_object(id).ok()?;
    if object.kind != gix::object::Kind::Tag {
        return None;
    }
    let data = object.data.clone();
    let (sig, signed) = gix::objs::TagRefIter::signature(&data)?;
    let tag = gix::objs::TagRef::from_bytes(&data, repo.object_hash()).ok()?;
    let email = tag
        .tagger()
        .ok()
        .flatten()
        .map(|t| t.email.to_str_lossy().into_owned())
        .unwrap_or_default();
    Some(crate::signatures::check(
        sig.data.as_ref(),
        signed.to_bstring().as_ref(),
        &email,
    ))
}

// ---- trees -----------------------------------------------------------------------------------

/// A path as the API takes it: relative, `/`-separated, no `.` or `..` segments.
pub fn clean_path(path: Option<&str>) -> Result<String> {
    let p = path.unwrap_or("").trim_matches('/');
    if p.split('/')
        .any(|s| s == "." || s == ".." || (s.is_empty() && !p.is_empty()))
        || p.contains('\0')
    {
        return Err(CodeError::PathNotFound);
    }
    Ok(p.to_owned())
}

fn root_tree(repo: &Repository, commit: ObjectId) -> Result<gix::Tree<'_>> {
    repo.find_commit(commit)
        .map_err(git_err)?
        .tree()
        .map_err(git_err)
}

/// The tree at `path` in `commit` (the root for ""), or None if there is none.
fn subtree_id(repo: &Repository, commit: ObjectId, path: &str) -> Result<Option<ObjectId>> {
    let root = root_tree(repo, commit)?;
    if path.is_empty() {
        return Ok(Some(root.id));
    }
    match root.lookup_entry_by_path(path).map_err(git_err)? {
        Some(e) if e.mode().is_tree() => Ok(Some(e.object_id())),
        _ => Ok(None),
    }
}

fn entry_kind(kind: EntryKind) -> (&'static str, bool) {
    match kind {
        EntryKind::Tree => ("dir", false),
        EntryKind::Blob => ("file", false),
        EntryKind::BlobExecutable => ("file", true),
        EntryKind::Link => ("symlink", false),
        EntryKind::Commit => ("submodule", false),
    }
}

/// A directory's entries: directories first, then the rest, each by name.
pub fn tree(repo: &Repository, commit: ObjectId, path: &str) -> Result<Vec<TreeEntry>> {
    let Some(tree_id) = subtree_id(repo, commit, path)? else {
        return Err(CodeError::PathNotFound);
    };
    let tree = repo.find_tree(tree_id).map_err(git_err)?;
    let decoded = tree.decode().map_err(git_err)?;
    let mut out = Vec::with_capacity(decoded.entries.len());
    for e in &decoded.entries {
        let (kind, executable) = entry_kind(e.mode.kind());
        let name = e.filename.to_str_lossy().into_owned();
        let size = match kind {
            "file" | "symlink" => repo.find_header(e.oid).ok().map(|h| h.size()),
            _ => None,
        };
        out.push(TreeEntry {
            path: if path.is_empty() {
                name.clone()
            } else {
                format!("{path}/{name}")
            },
            name,
            kind: kind.into(),
            executable,
            size,
            sha: e.oid.to_string(),
            last_commit: None,
        });
    }
    out.sort_by(|a, b| {
        (a.kind != "dir")
            .cmp(&(b.kind != "dir"))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}

/// For each entry of the directory `path` at `commit`, the last commit that changed it,
/// following first parents. One walk serves the whole directory: a commit whose directory tree
/// equals its parent's is skipped without looking inside.
pub fn last_commits(
    repo: &Repository,
    commit: ObjectId,
    path: &str,
) -> Result<HashMap<String, LastCommit>> {
    // (id, mode): a chmod, or a file that becomes a symlink, is a change too.
    type Entries = HashMap<Vec<u8>, (ObjectId, u16)>;
    let entries_of = |tree_id: Option<ObjectId>| -> Result<Entries> {
        let Some(id) = tree_id else {
            return Ok(HashMap::new());
        };
        let tree = repo.find_tree(id).map_err(git_err)?;
        let decoded = tree.decode().map_err(git_err)?;
        Ok(decoded
            .entries
            .iter()
            .map(|e| (e.filename.to_vec(), (e.oid.to_owned(), e.mode.value())))
            .collect())
    };
    let mut here = subtree_id(repo, commit, path)?;
    let mut pending: HashSet<Vec<u8>> = entries_of(here)?.into_keys().collect();
    let mut found = HashMap::new();
    let mut current = Some(commit);
    let mut walked = 0;
    while let Some(c) = current {
        if pending.is_empty() || walked >= MAX_WALK {
            break;
        }
        budget::check()?;
        walked += 1;
        let obj = repo.find_commit(c).map_err(git_err)?;
        let parent = obj.parent_ids().next().map(|p| p.detach());
        // Each directory is looked up once: this step's parent is the next step's commit.
        let there = match parent {
            Some(p) => subtree_id(repo, p, path)?,
            None => None,
        };
        if here != there {
            let now = entries_of(here)?;
            let before = entries_of(there)?;
            let changed: Vec<Vec<u8>> = pending
                .iter()
                .filter(|name| now.get(*name) != before.get(*name))
                .cloned()
                .collect();
            if !changed.is_empty() {
                let info = commit_basic(repo, c)?;
                let last = LastCommit {
                    sha: info.sha,
                    summary: info.summary,
                    author: info.author.name,
                    at: info.author.at,
                };
                for name in changed {
                    pending.remove(&name);
                    found.insert(name.to_str_lossy().into_owned(), last.clone());
                }
            }
        }
        here = there;
        current = parent;
    }
    Ok(found)
}

/// The directory's README (README.md, README, readme.markdown ...), if it has one small enough.
pub fn readme(
    repo: &Repository,
    commit: ObjectId,
    dir: &str,
    entries: &[TreeEntry],
) -> Result<Option<Readme>> {
    let pick = entries
        .iter()
        .filter(|e| e.kind == "file" || e.kind == "symlink")
        .filter(|e| {
            let n = e.name.to_lowercase();
            n == "readme" || n.starts_with("readme.")
        })
        .min_by_key(|e| {
            let n = e.name.to_lowercase();
            (!(n.ends_with(".md") || n.ends_with(".markdown")), n.len())
        });
    let Some(e) = pick else { return Ok(None) };
    let _ = dir;
    // A link: it's there, but its text is the link's target, not the README.
    if e.kind == "symlink" {
        return Ok(Some(Readme {
            path: e.path.clone(),
            text: None,
            unshown: Some("symlink".to_owned()),
        }));
    }
    if e.size.unwrap_or(u64::MAX) > MAX_README_BYTES {
        return Ok(Some(Readme {
            path: e.path.clone(),
            text: None,
            unshown: Some("too_large".to_owned()),
        }));
    }
    let blob = blob(repo, commit, &e.path)?;
    Ok(Some(match blob.text {
        Some(text) => Readme {
            path: e.path.clone(),
            text: Some(text),
            unshown: None,
        },
        None => Readme {
            path: e.path.clone(),
            text: None,
            unshown: Some("binary".to_owned()),
        },
    }))
}

// ---- files -----------------------------------------------------------------------------------

fn looks_binary(data: &[u8]) -> bool {
    data[..data.len().min(8000)].contains(&0)
}

/// The language a file is written in, by name, for display and the language breakdown.
pub fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "dockerfile" => return Some("Dockerfile"),
        "makefile" | "gnumakefile" => return Some("Makefile"),
        "cmakelists.txt" => return Some("CMake"),
        _ => {}
    }
    let ext = lower.rsplit_once('.').map(|(_, e)| e)?;
    Some(match ext {
        "rs" => "Rust",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TSX",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JSX",
        "go" => "Go",
        "py" | "pyi" => "Python",
        "rb" => "Ruby",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "C++",
        "cs" => "C#",
        "php" => "PHP",
        "scala" => "Scala",
        "ex" | "exs" => "Elixir",
        "erl" | "hrl" => "Erlang",
        "hs" => "Haskell",
        "ml" | "mli" => "OCaml",
        "clj" | "cljs" => "Clojure",
        "dart" => "Dart",
        "lua" => "Lua",
        "zig" => "Zig",
        "nim" => "Nim",
        "sh" | "bash" | "zsh" => "Shell",
        "ps1" => "PowerShell",
        "sql" => "SQL",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "scss" | "sass" => "SCSS",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "md" | "markdown" => "Markdown",
        "json" => "JSON",
        "yml" | "yaml" => "YAML",
        "toml" => "TOML",
        "xml" => "XML",
        "proto" => "Protocol Buffers",
        "graphql" | "gql" => "GraphQL",
        "tf" => "HCL",
        "nix" => "Nix",
        _ => return None,
    })
}

/// The file at `path` in `commit`.
pub fn blob(repo: &Repository, commit: ObjectId, path: &str) -> Result<BlobOut> {
    let root = root_tree(repo, commit)?;
    let entry = root
        .lookup_entry_by_path(path)
        .map_err(git_err)?
        .ok_or(CodeError::PathNotFound)?;
    if entry.mode().is_tree() || entry.mode().is_commit() {
        return Err(CodeError::PathNotFound);
    }
    let id = entry.object_id();
    let size = repo.find_header(id).map_err(git_err)?.size();
    let language = language(path).map(str::to_owned);
    if size > MAX_INLINE_BYTES {
        return Ok(BlobOut {
            path: path.to_owned(),
            sha: id.to_string(),
            size,
            binary: false,
            truncated: true,
            lines: None,
            language,
            text: None,
        });
    }
    let data = repo.find_blob(id).map_err(git_err)?.detach().data;
    let binary = looks_binary(&data);
    let text = (!binary).then(|| String::from_utf8_lossy(&data).into_owned());
    let lines = text.as_ref().map(|t| t.lines().count() as u64);
    Ok(BlobOut {
        path: path.to_owned(),
        sha: id.to_string(),
        size,
        binary,
        truncated: false,
        lines,
        language,
        text,
    })
}

/// The file's bytes, and whether they look like text.
/// The most `/raw` serves; larger files come from a clone.
pub const MAX_RAW_BYTES: u64 = 50 * 1024 * 1024;

pub fn raw(repo: &Repository, commit: ObjectId, path: &str) -> Result<(Vec<u8>, bool)> {
    let root = root_tree(repo, commit)?;
    let entry = root
        .lookup_entry_by_path(path)
        .map_err(git_err)?
        .ok_or(CodeError::PathNotFound)?;
    if entry.mode().is_tree() || entry.mode().is_commit() {
        return Err(CodeError::PathNotFound);
    }
    if repo.find_header(entry.object_id()).map_err(git_err)?.size() > MAX_RAW_BYTES {
        return Err(CodeError::TooLarge);
    }
    let data = repo
        .find_blob(entry.object_id())
        .map_err(git_err)?
        .detach()
        .data;
    let text = !looks_binary(&data);
    Ok((data, text))
}

// ---- history ---------------------------------------------------------------------------------

/// Whether `commit` changed `path`: its entry there differs from every parent's (a merge that
/// took one side's version did not change it).
fn touches(repo: &Repository, commit: &gix::Commit<'_>, path: &str) -> Result<bool> {
    let entry_at = |id: ObjectId| -> Result<Option<ObjectId>> {
        let root = root_tree(repo, id)?;
        Ok(root
            .lookup_entry_by_path(path)
            .map_err(git_err)?
            .map(|e| e.object_id()))
    };
    let mine = entry_at(commit.id)?;
    let parents: Vec<ObjectId> = commit.parent_ids().map(|p| p.detach()).collect();
    if parents.is_empty() {
        return Ok(mine.is_some());
    }
    for p in parents {
        if entry_at(p)? == mine {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Commits reachable from `from`, newest first (by commit time, as `git log`), skipping `skip`
/// and returning up to `limit`; only those that changed `path` when it is given. Also returns
/// whether more follow.
pub fn log(
    repo: &Repository,
    from: ObjectId,
    path: Option<&str>,
    skip: usize,
    limit: usize,
) -> Result<(Vec<CommitOut>, bool)> {
    let walk = repo
        .rev_walk([from])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            Default::default(),
        ))
        .all()
        .map_err(git_err)?;
    let mut out = Vec::with_capacity(limit);
    let mut matched = 0usize;
    for info in walk {
        budget::check()?;
        let info = info.map_err(git_err)?;
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            let commit = repo.find_commit(info.id).map_err(git_err)?;
            if !touches(repo, &commit, p)? {
                continue;
            }
        }
        matched += 1;
        if matched <= skip {
            continue;
        }
        if out.len() == limit {
            return Ok((out, true));
        }
        out.push(commit_out(repo, info.id)?);
    }
    Ok((out, false))
}

/// How many commits `from` reaches.
pub fn count_commits(repo: &Repository, from: ObjectId) -> Result<u64> {
    let walk = repo.rev_walk([from]).all().map_err(git_err)?;
    let mut n = 0;
    for info in walk {
        if n % 256 == 0 {
            budget::check()?;
        }
        info.map_err(git_err)?;
        n += 1;
    }
    Ok(n)
}

// ---- diffs -----------------------------------------------------------------------------------

fn lines_of(data: &[u8]) -> Vec<&[u8]> {
    if data.is_empty() {
        return Vec::new();
    }
    data.split_inclusive(|b| *b == b'\n').collect()
}

fn diff_line(kind: &str, old: Option<u32>, new: Option<u32>, l: &[u8]) -> DiffLine {
    let no_newline = !l.ends_with(b"\n");
    DiffLine {
        kind: kind.into(),
        old,
        new,
        text: String::from_utf8_lossy(l.strip_suffix(b"\n").unwrap_or(l)).into_owned(),
        no_newline,
    }
}

/// `-a,b` as git prints it: the count is left out when it is 1.
fn range(start: u32, len: u32) -> String {
    if len == 1 {
        format!("{start}")
    } else {
        format!("{start},{len}")
    }
}

/// Line counts and hunks of the change from `old` to `new`, as `git diff` computes them
/// (Myers, 3 lines of context).
pub fn diff_text(old: &[u8], new: &[u8], with_hunks: bool) -> (u32, u32, Vec<DiffHunk>) {
    let before = lines_of(old);
    let after = lines_of(new);
    // Tokens are lines, terminators included: the same split as `before` and `after`.
    let input = InternedInput::new(old, new);
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    let changes: Vec<gix::diff::blob::Hunk> = diff.hunks().collect();
    let additions = changes.iter().map(|h| h.after.end - h.after.start).sum();
    let deletions = changes.iter().map(|h| h.before.end - h.before.start).sum();
    if !with_hunks {
        return (additions, deletions, Vec::new());
    }
    // Changes whose context overlaps share one hunk, as in git.
    let mut hunks = Vec::new();
    let mut i = 0;
    while i < changes.len() {
        let mut j = i;
        while j + 1 < changes.len()
            && changes[j + 1].before.start <= changes[j].before.end + 2 * CONTEXT
        {
            j += 1;
        }
        let first = &changes[i];
        let last = &changes[j];
        let old_start = first.before.start.saturating_sub(CONTEXT);
        let new_start = first
            .after
            .start
            .saturating_sub(first.before.start - old_start);
        let old_end = (last.before.end + CONTEXT).min(before.len() as u32);
        let mut lines = Vec::new();
        let (mut o, mut n) = (old_start, new_start);
        for h in &changes[i..=j] {
            while o < h.before.start {
                lines.push(diff_line(
                    "ctx",
                    Some(o + 1),
                    Some(n + 1),
                    before[o as usize],
                ));
                o += 1;
                n += 1;
            }
            for k in h.before.clone() {
                lines.push(diff_line("del", Some(k + 1), None, before[k as usize]));
            }
            for k in h.after.clone() {
                lines.push(diff_line("add", None, Some(k + 1), after[k as usize]));
            }
            o = h.before.end;
            n = h.after.end;
        }
        while o < old_end {
            lines.push(diff_line(
                "ctx",
                Some(o + 1),
                Some(n + 1),
                before[o as usize],
            ));
            o += 1;
            n += 1;
        }
        let old_len = old_end - old_start;
        let new_len = n - new_start;
        // git numbers an empty side from the line before it.
        let old_no = if old_len == 0 {
            old_start
        } else {
            old_start + 1
        };
        let new_no = if new_len == 0 {
            new_start
        } else {
            new_start + 1
        };
        hunks.push(DiffHunk {
            header: format!(
                "@@ -{} +{} @@",
                range(old_no, old_len),
                range(new_no, new_len)
            ),
            lines,
        });
        i = j + 1;
    }
    (additions, deletions, hunks)
}

/// The most files one diff lists; a larger change says so (`files_truncated`).
pub const MAX_DIFF_FILES: usize = 3000;

pub(crate) fn blob_bytes(repo: &Repository, id: ObjectId) -> Result<Vec<u8>> {
    if id.is_null() {
        return Ok(Vec::new());
    }
    Ok(repo.find_blob(id).map_err(git_err)?.detach().data)
}

fn blob_size(repo: &Repository, id: ObjectId) -> Result<u64> {
    if id.is_null() {
        return Ok(0);
    }
    Ok(repo.find_header(id).map_err(git_err)?.size())
}

/// The files changed from tree `old` (None: the empty tree) to tree `new`, and whether the list
/// was cut at `MAX_DIFF_FILES`. `only` limits it to one path. Hunks are included while the
/// running total of lines stays under the inline limit.
pub fn diff_trees(
    repo: &Repository,
    old: Option<ObjectId>,
    new: ObjectId,
    only: Option<&str>,
) -> Result<(Vec<DiffFile>, bool)> {
    let old_tree = match old {
        Some(id) => Some(repo.find_tree(id).map_err(git_err)?),
        None => None,
    };
    let new_tree = repo.find_tree(new).map_err(git_err)?;
    let mut options = gix::diff::Options::default();
    options.track_path();
    options.track_rewrites(Some(gix::diff::Rewrites::default()));
    let changes = repo
        .diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(options))
        .map_err(git_err)?;
    use gix::object::tree::diff::ChangeDetached as C;
    let mut files = Vec::new();
    let mut inline_lines = 0usize;
    let mut truncated = false;
    for change in changes {
        budget::check()?;
        // (status, path, old path, old blob, new blob), or None for trees and submodules.
        // A type change between a file and a submodule shows as the file's deletion or addition.
        let entry: Option<(&str, String, Option<String>, ObjectId, ObjectId)> = match &change {
            C::Addition {
                location,
                entry_mode,
                id,
                ..
            } => entry_mode.is_blob_or_symlink().then(|| {
                (
                    "added",
                    location.to_string(),
                    None,
                    ObjectId::null(id.kind()),
                    *id,
                )
            }),
            C::Deletion {
                location,
                entry_mode,
                id,
                ..
            } => entry_mode.is_blob_or_symlink().then(|| {
                (
                    "deleted",
                    location.to_string(),
                    None,
                    *id,
                    ObjectId::null(id.kind()),
                )
            }),
            C::Modification {
                location,
                previous_entry_mode,
                previous_id,
                id,
                entry_mode,
                ..
            } => {
                match (
                    previous_entry_mode.is_blob_or_symlink(),
                    entry_mode.is_blob_or_symlink(),
                ) {
                    (true, true) => {
                        Some(("modified", location.to_string(), None, *previous_id, *id))
                    }
                    (true, false) => Some((
                        "deleted",
                        location.to_string(),
                        None,
                        *previous_id,
                        ObjectId::null(id.kind()),
                    )),
                    (false, true) => Some((
                        "added",
                        location.to_string(),
                        None,
                        ObjectId::null(id.kind()),
                        *id,
                    )),
                    (false, false) => None,
                }
            }
            C::Rewrite {
                source_location,
                location,
                source_id,
                id,
                entry_mode,
                copy,
                ..
            } => entry_mode.is_blob_or_symlink().then(|| {
                (
                    if *copy { "added" } else { "renamed" },
                    location.to_string(),
                    Some(source_location.to_string()),
                    *source_id,
                    *id,
                )
            }),
        };
        let Some((status, path, old_path, old_id, new_id)) = entry else {
            continue;
        };
        if only.is_some_and(|p| p != path) {
            continue;
        }
        if files.len() == MAX_DIFF_FILES {
            truncated = true;
            break;
        }
        let large = blob_size(repo, old_id)? > MAX_INLINE_BYTES
            || blob_size(repo, new_id)? > MAX_INLINE_BYTES;
        if large {
            files.push(DiffFile {
                path,
                old_path,
                status: status.into(),
                additions: 0,
                deletions: 0,
                binary: false,
                large: true,
                hunks_omitted: true,
                hunks: Vec::new(),
            });
            continue;
        }
        let a = blob_bytes(repo, old_id)?;
        let b = blob_bytes(repo, new_id)?;
        let binary = looks_binary(&a) || looks_binary(&b);
        let (additions, deletions, hunks, omitted) = if binary {
            (0, 0, Vec::new(), false)
        } else {
            // One diff: hunks are built and then dropped if they do not fit.
            let (add, del, h) = diff_text(&a, &b, true);
            let size = (add + del) as usize;
            let show = size <= MAX_FILE_DIFF_LINES
                && (only.is_some() || inline_lines + size <= MAX_INLINE_DIFF_LINES);
            if show {
                inline_lines += size;
                (add, del, h, false)
            } else {
                (add, del, Vec::new(), true)
            }
        };
        files.push(DiffFile {
            path,
            old_path,
            status: status.into(),
            additions,
            deletions,
            binary,
            large: false,
            hunks_omitted: omitted,
            hunks,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((files, truncated))
}

/// A commit's diff against its first parent.
pub fn commit_diff(
    repo: &Repository,
    commit: ObjectId,
    only: Option<&str>,
) -> Result<(Vec<DiffFile>, bool)> {
    let c = repo.find_commit(commit).map_err(git_err)?;
    let new = c.tree_id().map_err(git_err)?.detach();
    let old = match c.parent_ids().next() {
        Some(p) => Some(
            repo.find_commit(p.detach())
                .map_err(git_err)?
                .tree_id()
                .map_err(git_err)?
                .detach(),
        ),
        None => None,
    };
    diff_trees(repo, old, new, only)
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct Comparison {
    pub base: String,
    pub head: String,
    /// None when the two share no history.
    pub merge_base: Option<String>,
    /// Commits in `head` that `base` does not have.
    pub ahead: u64,
    /// Commits in `base` that `head` does not have.
    pub behind: u64,
    /// The first 250 of the `ahead` commits, oldest first.
    pub commits: Vec<CommitOut>,
    pub files: Vec<DiffFile>,
    /// More files changed than are listed.
    pub files_truncated: bool,
}

fn count_range(repo: &Repository, tip: ObjectId, hidden: ObjectId) -> Result<u64> {
    let walk = repo
        .rev_walk([tip])
        .with_hidden([hidden])
        .all()
        .map_err(git_err)?;
    let mut n = 0;
    for info in walk {
        if n % 256 == 0 {
            budget::check()?;
        }
        info.map_err(git_err)?;
        n += 1;
    }
    Ok(n)
}

/// How many branches one listing counts ahead and behind for.
pub const DIVERGENCE_LIMIT: usize = 50;

/// Fills in how far each of the first [`DIVERGENCE_LIMIT`] branches is from the default one. A
/// branch whose count fails, or that the request's time budget does not reach, is left uncounted.
pub fn count_divergence(repo: &Repository, refs: &mut [RefOut], default_branch: &str) {
    let Ok(Some(base)) = branch_tip(repo, default_branch) else {
        return;
    };
    for r in refs.iter_mut().take(DIVERGENCE_LIMIT) {
        let Ok(tip) = ObjectId::from_hex(r.sha.as_bytes()) else {
            continue;
        };
        let counted = if tip == base {
            Ok((0, 0))
        } else {
            count_range(repo, tip, base).and_then(|a| Ok((a, count_range(repo, base, tip)?)))
        };
        let Ok((ahead, behind)) = counted else {
            return;
        };
        (r.ahead, r.behind) = (Some(ahead), Some(behind));
    }
}

/// `base...head`: what `head` would bring to `base`.
pub fn compare(
    repo: &Repository,
    base: ObjectId,
    head: ObjectId,
    only: Option<&str>,
) -> Result<Comparison> {
    let merge_base = match repo.merge_base(base, head) {
        Ok(id) => Some(id.detach()),
        Err(gix::repository::merge_base::Error::NotFound { .. }) => None,
        Err(e) => return Err(git_err(e)),
    };
    let (commits, ahead) = range_commits(repo, base, head)?;
    let behind = count_range(repo, base, head)?;
    let new = repo
        .find_commit(head)
        .map_err(git_err)?
        .tree_id()
        .map_err(git_err)?
        .detach();
    let old = match merge_base {
        Some(mb) => Some(
            repo.find_commit(mb)
                .map_err(git_err)?
                .tree_id()
                .map_err(git_err)?
                .detach(),
        ),
        None => None,
    };
    let (files, files_truncated) = diff_trees(repo, old, new, only)?;
    Ok(Comparison {
        base: base.to_string(),
        head: head.to_string(),
        merge_base: merge_base.map(|m| m.to_string()),
        ahead,
        behind,
        commits,
        files,
        files_truncated,
    })
}

/// The commits `head` has that `base` does not: the first 250, oldest first (the start of the
/// change, as a reviewer reads it), and how many there are in all.
pub fn range_commits(
    repo: &Repository,
    base: ObjectId,
    head: ObjectId,
) -> Result<(Vec<CommitOut>, u64)> {
    let walk = repo
        .rev_walk([head])
        .with_hidden([base])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            Default::default(),
        ))
        .all()
        .map_err(git_err)?;
    let mut ids = Vec::new();
    for info in walk {
        if ids.len() % 256 == 0 {
            budget::check()?;
        }
        ids.push(info.map_err(git_err)?.id);
    }
    let mut commits = Vec::new();
    for id in ids.iter().rev().take(250) {
        commits.push(commit_out(repo, *id)?);
    }
    Ok((commits, ids.len() as u64))
}

// ---- change requests -------------------------------------------------------------------------

/// A branch's tip: `refs/heads/<name>` only, never a tag or a sha.
pub fn branch_tip(repo: &Repository, name: &str) -> Result<Option<ObjectId>> {
    if name.is_empty() || gix::validate::reference::name_partial(name.as_bytes().into()).is_err() {
        return Ok(None);
    }
    match repo.try_find_reference(format!("refs/heads/{name}").as_str()) {
        Ok(Some(mut r)) => Ok(Some(r.peel_to_id().map_err(git_err)?.detach())),
        Ok(None) => Ok(None),
        Err(e) => Err(git_err(e)),
    }
}

/// A commit's tree.
pub fn tree_of(repo: &Repository, commit: ObjectId) -> Result<ObjectId> {
    Ok(repo
        .find_commit(commit)
        .map_err(git_err)?
        .tree_id()
        .map_err(git_err)?
        .detach())
}

/// The best common ancestor of two commits, if they share history.
pub fn merge_base_of(repo: &Repository, a: ObjectId, b: ObjectId) -> Result<Option<ObjectId>> {
    match repo.merge_base(a, b) {
        Ok(id) => Ok(Some(id.detach())),
        Err(gix::repository::merge_base::Error::NotFound { .. }) => Ok(None),
        Err(e) => Err(git_err(e)),
    }
}

/// Whether `ancestor` is `of` or in its history.
pub fn is_ancestor(repo: &Repository, ancestor: ObjectId, of: ObjectId) -> Result<bool> {
    Ok(ancestor == of || merge_base_of(repo, ancestor, of)? == Some(ancestor))
}

// ---- comment anchors ---------------------------------------------------------------------------

/// A file's text at a commit, if it is there and is text (a comment anchors to lines).
pub fn text_at(repo: &Repository, commit: ObjectId, path: &str) -> Result<Option<Vec<u8>>> {
    match raw(repo, commit, path) {
        Ok((data, true)) => Ok(Some(data)),
        Ok((_, false)) | Err(CodeError::PathNotFound) | Err(CodeError::TooLarge) => Ok(None),
        Err(e) => Err(e),
    }
}

/// How files moved between two commits: renames (old path to new) and deletions. Worked out
/// once per pair of commits, however many comments ask.
#[derive(Debug, Clone, Default)]
pub struct PathMoves {
    renamed: HashMap<String, String>,
    deleted: HashSet<String>,
}

impl PathMoves {
    /// Where `path` in the first commit is in the second: the same path, a new one, or gone.
    pub fn follow(&self, path: &str) -> Option<String> {
        if let Some(to) = self.renamed.get(path) {
            return Some(to.clone());
        }
        (!self.deleted.contains(path)).then(|| path.to_owned())
    }
}

pub fn path_moves(repo: &Repository, from: ObjectId, to: ObjectId) -> Result<PathMoves> {
    let mut moves = PathMoves::default();
    if from == to {
        return Ok(moves);
    }
    let old_tree = repo.find_tree(tree_of(repo, from)?).map_err(git_err)?;
    let new_tree = repo.find_tree(tree_of(repo, to)?).map_err(git_err)?;
    let mut options = gix::diff::Options::default();
    options.track_path();
    options.track_rewrites(Some(gix::diff::Rewrites::default()));
    let changes = repo
        .diff_tree_to_tree(Some(&old_tree), Some(&new_tree), Some(options))
        .map_err(git_err)?;
    use gix::object::tree::diff::ChangeDetached as C;
    for change in changes {
        budget::check()?;
        match &change {
            C::Rewrite {
                source_location,
                location,
                copy: false,
                ..
            } => {
                moves
                    .renamed
                    .insert(source_location.to_string(), location.to_string());
            }
            C::Deletion { location, .. } => {
                moves.deleted.insert(location.to_string());
            }
            _ => {}
        }
    }
    Ok(moves)
}

/// Where lines `start..=end` (1-based) of `old` are in `new`: moved by the changes above them,
/// or `None` if any of them was changed or removed (a comment on them is outdated). For
/// keeping comments on the lines they were written on as a change request gets new revisions.
pub fn map_lines(old: &[u8], new: &[u8], start: u32, end: u32) -> Option<(u32, u32)> {
    if start == 0 || end < start {
        return None;
    }
    // Lines compare without their terminators: a last line gaining its newline (as lines are
    // appended after it) is the same line.
    let terminated = |t: &[u8]| {
        let mut v = t.to_vec();
        if !v.is_empty() && !v.ends_with(b"\n") {
            v.push(b'\n');
        }
        v
    };
    let (old_t, new_t) = (terminated(old), terminated(new));
    let (old, new) = (old_t.as_slice(), new_t.as_slice());
    let input = InternedInput::new(old, new);
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    // 0-based, half-open, as the hunks are.
    let (s, e) = (start - 1, end);
    if e as usize > lines_of(old).len() {
        return None;
    }
    let mut shift: i64 = 0;
    for h in diff.hunks() {
        if h.before.start >= e && h.before.start != h.before.end {
            // A change entirely below the range: the lines stay where they are.
            break;
        }
        if h.before.start == h.before.end && h.before.start >= e {
            // A pure insertion at or below the range's end: below it.
            break;
        }
        let touches = if h.before.start == h.before.end {
            // An insertion inside the range splits it: the lines no longer read as written.
            h.before.start > s && h.before.start < e
        } else {
            h.before.start < e && h.before.end > s
        };
        if touches {
            return None;
        }
        shift += i64::from(h.after.end - h.after.start) - i64::from(h.before.end - h.before.start);
    }
    let map = |l: u32| u32::try_from(i64::from(l) + shift).ok();
    Some((map(start)?, map(end)?))
}

// ---- blame -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct BlameRange {
    /// First line, 1-based, in the file at the requested commit.
    pub start: u32,
    /// Last line, inclusive.
    pub end: u32,
    pub commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct BlameOut {
    pub path: String,
    pub ranges: Vec<BlameRange>,
    /// Each commit the ranges name, once.
    pub commits: Vec<CommitOut>,
}

/// Which commit last changed each line, following the file across renames as `git blame` does.
/// Files over 1 MB are refused: blame reads every version in the file's history.
pub fn blame(repo: &Repository, commit: ObjectId, path: &str) -> Result<BlameOut> {
    let b = blob(repo, commit, path)?;
    if b.truncated {
        return Err(CodeError::TooLarge);
    }
    if b.binary {
        return Ok(BlameOut {
            path: path.to_owned(),
            ranges: Vec::new(),
            commits: Vec::new(),
        });
    }
    budget::check()?;
    let options = gix::repository::blame_file::Options {
        rewrites: Some(gix::diff::Rewrites::default()),
        ..Default::default()
    };
    let outcome = repo
        .blame_file(BStr::new(path.as_bytes()), commit, options)
        .map_err(git_err)?;
    let mut ranges: Vec<BlameRange> = outcome
        .entries
        .iter()
        .map(|e| BlameRange {
            start: e.start_in_blamed_file + 1,
            end: e.start_in_blamed_file + e.len.get(),
            commit: e.commit_id.to_string(),
        })
        .collect();
    ranges.sort_by_key(|r| r.start);
    let mut seen = HashSet::new();
    let mut commits = Vec::new();
    for r in &ranges {
        if seen.insert(r.commit.clone()) {
            let id = ObjectId::from_hex(r.commit.as_bytes()).map_err(git_err)?;
            commits.push(commit_out(repo, id)?);
        }
    }
    Ok(BlameOut {
        path: path.to_owned(),
        ranges,
        commits,
    })
}

// ---- languages -------------------------------------------------------------------------------

/// Bytes of each language in the whole tree at `commit`, largest first. Vendored, generated
/// and lock files are left out, as they would swamp what the repository is written in.
pub fn languages(repo: &Repository, commit: ObjectId) -> Result<Vec<(String, u64)>> {
    fn skip_dir(name: &[u8]) -> bool {
        matches!(
            name,
            b"node_modules" | b"vendor" | b"dist" | b"build" | b"target" | b".git" | b"third_party"
        )
    }
    fn skip_file(name: &str) -> bool {
        name.ends_with(".lock")
            || name.ends_with("-lock.json")
            || name.ends_with(".min.js")
            || name.ends_with(".min.css")
            || name == "pnpm-lock.yaml"
    }
    let mut totals: HashMap<&'static str, u64> = HashMap::new();
    let mut stack = vec![(root_tree(repo, commit)?.id, String::new())];
    while let Some((id, prefix)) = stack.pop() {
        budget::check()?;
        let tree = repo.find_tree(id).map_err(git_err)?;
        let decoded = tree.decode().map_err(git_err)?;
        for e in &decoded.entries {
            let name = e.filename.to_str_lossy();
            match e.mode.kind() {
                EntryKind::Tree => {
                    if !skip_dir(e.filename) {
                        stack.push((e.oid.to_owned(), format!("{prefix}{name}/")));
                    }
                }
                EntryKind::Blob | EntryKind::BlobExecutable => {
                    if skip_file(&name) {
                        continue;
                    }
                    if let Some(lang) = language(&name) {
                        let size = repo.find_header(e.oid).map_err(git_err)?.size();
                        *totals.entry(lang).or_default() += size;
                    }
                }
                _ => {}
            }
        }
    }
    let mut out: Vec<(String, u64)> = totals.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_changes_above_and_go_when_touched() {
        let old = b"a\nb\nc\nd\ne\n";
        // Unchanged.
        assert_eq!(map_lines(old, old, 2, 3), Some((2, 3)));
        // Two lines inserted on top, one removed above: shifted by the difference.
        assert_eq!(map_lines(old, b"x\ny\na\nb\nc\nd\ne\n", 3, 4), Some((5, 6)));
        assert_eq!(map_lines(old, b"b\nc\nd\ne\n", 3, 3), Some((2, 2)));
        // A change right below the range leaves it alone.
        assert_eq!(map_lines(old, b"a\nb\nC\nd\ne\n", 1, 2), Some((1, 2)));
        // A line of the range changed, removed, or split by an insertion: gone.
        assert_eq!(map_lines(old, b"a\nB\nc\nd\ne\n", 2, 3), None);
        assert_eq!(map_lines(old, b"a\nc\nd\ne\n", 2, 2), None);
        assert_eq!(map_lines(old, b"a\nb\nx\nc\nd\ne\n", 2, 3), None);
        // An insertion right after the range is below it.
        assert_eq!(map_lines(old, b"a\nb\nx\nc\nd\ne\n", 1, 2), Some((1, 2)));
        // A last line without its newline, with lines appended after it: unchanged.
        assert_eq!(map_lines(b"a\nb\nc", b"a\nb\nc\nd\n", 3, 3), Some((3, 3)));
        assert_eq!(map_lines(b"a\nb\nc", b"a\nb\nc\n", 3, 3), Some((3, 3)));
        // Nonsense ranges.
        assert_eq!(map_lines(old, old, 0, 1), None);
        assert_eq!(map_lines(old, old, 3, 2), None);
        assert_eq!(map_lines(old, old, 5, 6), None);
    }

    #[test]
    fn revision_syntax_is_not_a_ref() {
        for bad in [
            "main~1",
            "main^",
            "a..b",
            "HEAD@{1}",
            "-x",
            ":/msg",
            "main:path",
            "",
        ] {
            assert!(!plain_ref(bad), "{bad}");
        }
        for ok in [
            "main",
            "feature/login",
            "v1.2.0",
            "refs/heads/main",
            "abc1234",
        ] {
            assert!(plain_ref(ok), "{ok}");
        }
    }

    #[test]
    fn paths_stay_inside_the_tree() {
        assert_eq!(clean_path(Some("/src/main.rs/")).unwrap(), "src/main.rs");
        assert_eq!(clean_path(None).unwrap(), "");
        for bad in ["../etc", "a/../b", "a//b", "./a"] {
            assert!(clean_path(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn hunks_follow_git() {
        let old = b"a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
        let new = b"a\nb\nc\nD\ne\nf\ng\nh\ni\nj\nk\n";
        let (add, del, hunks) = diff_text(old, new, true);
        assert_eq!((add, del), (2, 1));
        // Changes 7 lines apart share one hunk (their contexts overlap).
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].header, "@@ -1,10 +1,11 @@");
        let (_, _, fresh) = diff_text(b"", b"x\ny\n", true);
        assert_eq!(fresh[0].header, "@@ -0,0 +1,2 @@");
        // One-line sides print no count, as in git.
        let (_, _, one) = diff_text(b"a\n", b"b\n", true);
        assert_eq!(one[0].header, "@@ -1 +1 @@");
        // A missing final newline is marked, and a carriage return is kept.
        let (_, _, eol) = diff_text(b"a\r\n", b"a", true);
        assert_eq!(eol[0].lines[0].text, "a\r");
        assert!(eol[0].lines[1].no_newline);
    }
}
