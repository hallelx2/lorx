//! Reading code over the API (HAL-1492): refs, trees, files, history, diffs, compare, blame
//! and a repository's stats. Every endpoint needs `code: read` (a private repository is 404 to
//! anyone who cannot see it), resolves `?ref=` to a commit and names that commit in the
//! answer, so a page can link to exactly what it showed. The git work is in [`crate::code`],
//! on a blocking thread.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use gix::ObjectId;
use lorx_core::Repo;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    authz::{Action, Area, Principal},
    code::{
        self, BlameOut, BlobOut, CodeError, CommitOut, Comparison, DiffFile, Readme, RefOut,
        TreeEntry,
    },
    error::{ApiError, ApiResult, ErrorBody},
    signatures,
    state::AppState,
};

use super::repos::load;

impl From<CodeError> for ApiError {
    fn from(e: CodeError) -> Self {
        match e {
            CodeError::RefNotFound => ApiError::new(
                StatusCode::NOT_FOUND,
                "ref_not_found",
                "No such branch, tag or commit.",
            ),
            CodeError::PathNotFound => ApiError::new(
                StatusCode::NOT_FOUND,
                "path_not_found",
                "Nothing at that path in this commit.",
            ),
            CodeError::Empty => ApiError::new(
                StatusCode::CONFLICT,
                "empty_repository",
                "This repository has no commits yet. Push one first.",
            ),
            CodeError::TooExpensive => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "too_expensive",
                "That takes too long to work out right now. Narrow it down (a path, a nearer commit) or try again.",
            ),
            CodeError::TooLarge => ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "file_too_large",
                "That file is too large for this. Clone the repository to see it.",
            ),
            CodeError::Git(m) => ApiError::internal(m),
        }
    }
}

async fn readable(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
) -> ApiResult<Repo> {
    load(state, principal, owner, name, Action::Read(Area::Code)).await
}

/// Code reads running at once, server-wide: each holds a blocking thread while it works.
fn reads() -> &'static std::sync::Arc<tokio::sync::Semaphore> {
    static READS: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    READS.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        std::sync::Arc::new(tokio::sync::Semaphore::new((cores * 2).max(4)))
    })
}

/// How long one read may work before it gives up (below the API's 30 s request timeout).
const READ_BUDGET: std::time::Duration = std::time::Duration::from_secs(25);

/// Sets the cancel flag when the request that owns it is dropped (the client left, or the
/// request timed out), so the blocking work behind it stops at its next check.
struct CancelOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Runs `f` with the repository open on a blocking thread, within the read budget. `detached`
/// work (filling a cache) is not cancelled when a waiting request goes away.
async fn run<T: Send + 'static>(
    state: &AppState,
    repo: &Repo,
    detached: bool,
    f: impl FnOnce(&gix::Repository) -> Result<T, CodeError> + Send + 'static,
) -> Result<T, CodeError> {
    let permit = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        reads().clone().acquire_owned(),
    )
    .await
    .map_err(|_| CodeError::TooExpensive)?
    .map_err(|_| CodeError::TooExpensive)?;
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _guard = (!detached).then(|| CancelOnDrop(cancelled.clone()));
    let budget = code::budget::Budget {
        deadline: std::time::Instant::now() + READ_BUDGET,
        cancelled,
    };
    let path = state.data.repo(&repo.id);
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        code::budget::with(budget, || {
            let r = code::open(&path)?;
            f(&r)
        })
    })
    .await
    .map_err(|e| CodeError::Git(e.to_string()))?
}

/// Runs `f` with the repository open, on a blocking thread, for this request.
pub(crate) async fn with_repo<T: Send + 'static>(
    state: &AppState,
    repo: &Repo,
    f: impl FnOnce(&gix::Repository) -> Result<T, CodeError> + Send + 'static,
) -> ApiResult<T> {
    run(state, repo, false, f).await.map_err(Into::into)
}

/// The cache key for `commit` and `path`: long paths are hashed, so a key always fits.
fn cache_key(commit: ObjectId, path: &str) -> String {
    if path.len() <= 200 {
        format!("{commit}:{path}")
    } else {
        use sha2::Digest;
        format!(
            "{commit}:#{}",
            hex::encode(sha2::Sha256::digest(path.as_bytes()))
        )
    }
}

/// Stores a computed result; a failure is logged, never turned into a failed read.
async fn cache_put(state: &AppState, repo_id: &str, kind: &str, key: &str, value: &str) {
    if let Err(e) = state.store.code_cache_put(repo_id, kind, key, value).await {
        tracing::warn!(error = %e, kind, "could not cache a code read");
    }
}

type Pending = futures_util::future::Shared<
    futures_util::future::BoxFuture<'static, Result<String, CodeError>>,
>;

/// Work in progress per cache key, so concurrent readers of an uncached directory share one
/// computation instead of each starting their own.
fn in_flight() -> &'static std::sync::Mutex<std::collections::HashMap<String, Pending>> {
    static IN_FLIGHT: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Pending>>,
    > = std::sync::OnceLock::new();
    IN_FLIGHT.get_or_init(Default::default)
}

#[derive(Deserialize, IntoParams)]
pub struct AtRef {
    /// A branch, tag or commit sha. The default branch when left out.
    #[serde(rename = "ref")]
    pub r#ref: Option<String>,
    /// A path in the tree, `/`-separated. The root when left out.
    pub path: Option<String>,
}

// ---- refs ------------------------------------------------------------------------------------

#[derive(Deserialize, IntoParams)]
pub struct RefsQuery {
    /// `branch` (default) or `tag`.
    pub kind: Option<String>,
    /// Only names containing this, ignoring case.
    pub q: Option<String>,
    /// Count how far each branch is ahead of and behind the default branch (the first 50).
    pub divergence: Option<bool>,
}

#[derive(Serialize, ToSchema)]
pub struct RefList {
    pub items: Vec<RefOut>,
}

/// Branches (the default first, then the most recently committed) or tags.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/refs",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), RefsQuery),
    responses((status = 200, body = RefList), (status = 404, body = ErrorBody))
)]
pub async fn refs(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<RefsQuery>,
) -> ApiResult<Json<RefList>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let kind = match q.kind.as_deref() {
        None | Some("branch") => "branch",
        Some("tag") => "tag",
        Some(_) => return Err(ApiError::field("kind", "Use branch or tag.")),
    };
    let rules = state.store.branch_rules(&repo.id).await?;
    let default = repo.default_branch.clone();
    let divergence = kind == "branch" && q.divergence == Some(true);
    let items = with_repo(&state, &repo, move |r| {
        let mut refs = code::refs(r, kind, q.q.as_deref(), &default, |b| {
            rules.iter().any(|rule| rule.matches(b))
        })?;
        if divergence {
            code::count_divergence(r, &mut refs, &default);
        }
        Ok(refs)
    })
    .await?;
    let mut items = items;
    signatures::resolve(
        &state,
        items.iter_mut().filter_map(|r| r.signature.as_mut()),
    )
    .await?;
    Ok(Json(RefList { items }))
}

// ---- tree ------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct TreeOut {
    /// The commit `ref` resolved to.
    pub commit: CommitOut,
    pub path: String,
    pub entries: Vec<TreeEntry>,
    /// The directory's README, when it has one of at most 256 KB.
    pub readme: Option<Readme>,
}

/// A directory: its entries with the last commit that changed each, and its README.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/tree",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses(
        (status = 200, body = TreeOut),
        (status = 404, description = "`ref_not_found`, `path_not_found`, or no such repository", body = ErrorBody),
        (status = 409, description = "`empty_repository`", body = ErrorBody),
    )
)]
pub async fn tree(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Response> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let path = code::clean_path(q.path.as_deref())?;
    let default = repo.default_branch.clone();
    let (commit_id, commit) = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        Ok((id, code::commit_out(r, id)?))
    })
    .await?;
    let mut commit = commit;
    resolve_commits(&state, [&mut commit]).await?;
    // A listing never changes for a given commit: computed once (entries, sizes, last commits,
    // README) and read from the cache after that.
    // The cached part is served as stored, never decoded: a 10k-entry directory is megabytes of
    // JSON.
    let key = cache_key(commit_id, &path);
    let respond = |cached: &str| -> ApiResult<Response> {
        let head = serde_json::json!({ "commit": &commit, "path": &path }).to_string();
        // `{"commit":…,"path":…}` + `{"entries":…,"readme":…}` → one object.
        let body = format!("{},{}", &head[..head.len() - 1], &cached[1..]);
        Ok((
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "private, no-cache"),
            ],
            body,
        )
            .into_response())
    };
    if let Some(v) = state.store.code_cache_get(&repo.id, "tree", &key).await?
        && v.starts_with("{\"entries\":")
    {
        return respond(&v);
    }
    let pending = {
        let flight = format!("{}:{key}", repo.id);
        let mut map = in_flight().lock().expect("in-flight map");
        if let Some(p) = map.get(&flight) {
            p.clone()
        } else {
            use futures_util::FutureExt;
            let (state2, repo2, path2, key2, flight2) = (
                state.clone(),
                repo.clone(),
                path.clone(),
                key.clone(),
                flight.clone(),
            );
            // Detached: the listing is finished and cached even if every waiting reader leaves.
            let task = tokio::spawn(async move {
                let out = run(&state2, &repo2, true, move |r| {
                    let mut entries = code::tree(r, commit_id, &path2)?;
                    let readme = code::readme(r, commit_id, &path2, &entries)?;
                    let last = code::last_commits(r, commit_id, &path2)?;
                    for e in &mut entries {
                        e.last_commit = last.get(&e.name).cloned();
                    }
                    Ok(serde_json::json!({ "entries": entries, "readme": readme }).to_string())
                })
                .await;
                if let Ok(v) = &out {
                    cache_put(&state2, &repo2.id, "tree", &key2, v).await;
                }
                in_flight().lock().expect("in-flight map").remove(&flight2);
                out
            });
            let p: Pending = async move { task.await.map_err(|e| CodeError::Git(e.to_string()))? }
                .boxed()
                .shared();
            map.insert(flight, p.clone());
            p
        }
    };
    let v = pending.await?;
    respond(&v)
}

// ---- files -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct BlobResponse {
    pub commit: CommitOut,
    #[serde(flatten)]
    pub blob: BlobOut,
    /// The raw bytes, from the API.
    pub raw_url: String,
}

/// A file: size, language, line count, and its text when it is text and at most 1 MB.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/blob",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses(
        (status = 200, body = BlobResponse),
        (status = 404, description = "`ref_not_found`, `path_not_found`, or no such repository", body = ErrorBody),
        (status = 409, description = "`empty_repository`", body = ErrorBody),
    )
)]
pub async fn blob(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Json<BlobResponse>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let path = code::clean_path(q.path.as_deref())?;
    if path.is_empty() {
        return Err(CodeError::PathNotFound.into());
    }
    let default = repo.default_branch.clone();
    let (commit, blob) = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        Ok((code::commit_out(r, id)?, code::blob(r, id, &path)?))
    })
    .await?;
    let mut commit = commit;
    resolve_commits(&state, [&mut commit]).await?;
    let raw_url = format!(
        "{}/api/v1/repos/{}/{}/raw?ref={}&path={}",
        state.config.public_base(),
        repo.owner_username,
        repo.name,
        commit.sha,
        urlencode(&blob.path),
    );
    Ok(Json(BlobResponse {
        commit,
        blob,
        raw_url,
    }))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The image type of `data`, told by its own leading bytes (never its name): raster formats a
/// browser draws and cannot run. SVG is not among them, since it can carry script.
fn raster_image_type(data: &[u8]) -> Option<&'static str> {
    const TYPES: &[(&[u8], &str)] = &[
        (b"\x89PNG\r\n\x1a\n", "image/png"),
        (b"\xff\xd8\xff", "image/jpeg"),
        (b"GIF87a", "image/gif"),
        (b"GIF89a", "image/gif"),
        (b"\x00\x00\x01\x00", "image/x-icon"),
    ];
    if let Some((_, t)) = TYPES.iter().find(|(magic, _)| data.starts_with(magic)) {
        return Some(t);
    }
    // RIFF....WEBP, and ISO media files of brand avif.
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if data.len() >= 12
        && &data[4..8] == b"ftyp"
        && (&data[8..12] == b"avif" || &data[8..12] == b"avis")
    {
        return Some("image/avif");
    }
    None
}

/// A file's bytes. Served as plain text, as a raster image (by its own bytes, so a README's
/// pictures show), or as an attachment; never as HTML or SVG, and sandboxed, so a pushed web
/// page can never run on the API's origin.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/raw",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses((status = 200, description = "The file's bytes"), (status = 404, body = ErrorBody))
)]
pub async fn raw(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Response> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let path = code::clean_path(q.path.as_deref())?;
    if path.is_empty() {
        return Err(CodeError::PathNotFound.into());
    }
    let default = repo.default_branch.clone();
    let file = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let (data, text) = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        code::raw(r, id, &path)
    })
    .await?;
    let image = if text { None } else { raster_image_type(&data) };
    let mut res = Response::new(Body::from(data));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(match (text, image) {
            (true, _) => "text/plain; charset=utf-8",
            (false, Some(t)) => t,
            (false, None) => "application/octet-stream",
        }),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    let safe: String = file
        .chars()
        .filter(|c| c.is_ascii_graphic() && *c != '"' && *c != '\\')
        .collect();
    if let Ok(v) = HeaderValue::from_str(&format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if text || image.is_some() {
            "inline"
        } else {
            "attachment"
        },
        if safe.is_empty() { "file" } else { &safe },
        urlencode(&file).replace('/', "%2F"),
    )) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(res.into_response())
}

// ---- history ---------------------------------------------------------------------------------

#[derive(Deserialize, IntoParams)]
pub struct CommitsQuery {
    #[serde(rename = "ref")]
    pub r#ref: Option<String>,
    /// Only commits that changed this path.
    pub path: Option<String>,
    /// The `next_cursor` of the previous page.
    pub cursor: Option<String>,
    /// Up to 100; 30 by default.
    pub limit: Option<usize>,
}

#[derive(Serialize, ToSchema)]
pub struct CommitList {
    pub items: Vec<CommitOut>,
    pub next_cursor: Option<String>,
}

/// History, newest first, like `git log`; only commits that changed `path` when it is given.
#[utoipa::path(
    operation_id = "code_commits",
    get,
    path = "/repos/{owner}/{repo}/commits",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), CommitsQuery),
    responses((status = 200, body = CommitList), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub async fn commits(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<CommitsQuery>,
) -> ApiResult<Json<CommitList>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let path = code::clean_path(q.path.as_deref())?;
    let limit = q.limit.unwrap_or(30).clamp(1, 100);
    let skip: usize = match q.cursor.as_deref() {
        None => 0,
        Some(c) => c
            .parse()
            .map_err(|_| ApiError::field("cursor", "Use the next_cursor of the previous page."))?,
    };
    let default = repo.default_branch.clone();
    let (items, more) = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        code::log(
            r,
            id,
            Some(path.as_str()).filter(|p| !p.is_empty()),
            skip,
            limit,
        )
    })
    .await?;
    let mut items = items;
    resolve_commits(&state, items.iter_mut()).await?;
    Ok(Json(CommitList {
        next_cursor: more.then(|| (skip + items.len()).to_string()),
        items,
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct DiffQuery {
    /// Only this file's diff, with all its hunks.
    pub file: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct CommitDetail {
    pub commit: CommitOut,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<DiffFile>,
    /// More files changed than are listed (over 3,000).
    pub files_truncated: bool,
    /// Checks and deployments other GitHub Apps reported for this commit.
    pub checks: crate::github_external::CommitChecksOut,
}

/// One commit and its diff against its first parent.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/commits/{sha}",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), ("sha" = String, Path), DiffQuery),
    responses((status = 200, body = CommitDetail), (status = 404, body = ErrorBody))
)]
pub async fn commit(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, sha)): Path<(String, String, String)>,
    Query(q): Query<DiffQuery>,
) -> ApiResult<Json<CommitDetail>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let only = match q.file.as_deref() {
        Some(f) => Some(code::clean_path(Some(f))?),
        None => None,
    };
    let default = repo.default_branch.clone();
    let (commit, (files, files_truncated)) = with_repo(&state, &repo, move |r| {
        if !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CodeError::RefNotFound);
        }
        let id = code::resolve(r, &default, Some(&sha))?;
        Ok((
            code::commit_out(r, id)?,
            code::commit_diff(r, id, only.as_deref())?,
        ))
    })
    .await?;
    let mut commit = commit;
    resolve_commits(&state, [&mut commit]).await?;
    let checks = crate::github_external::report(&state, &repo.id, &commit.sha).await;
    Ok(Json(CommitDetail {
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        commit,
        files,
        files_truncated,
        checks,
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct CompareQuery {
    /// What the changes would land on: a branch, tag or sha.
    pub base: String,
    /// Where the changes are.
    pub head: String,
    /// Only this file's diff, with all its hunks.
    pub file: Option<String>,
}

/// `base...head`: the commits `head` has that `base` does not, and the diff from their merge
/// base, as a change request would show it.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/compare",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), CompareQuery),
    responses((status = 200, body = Comparison), (status = 404, body = ErrorBody))
)]
pub async fn compare(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<CompareQuery>,
) -> ApiResult<Json<Comparison>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let only = match q.file.as_deref() {
        Some(f) => Some(code::clean_path(Some(f))?),
        None => None,
    };
    let default = repo.default_branch.clone();
    let out = with_repo(&state, &repo, move |r| {
        let base = code::resolve(r, &default, Some(&q.base))?;
        let head = code::resolve(r, &default, Some(&q.head))?;
        code::compare(r, base, head, only.as_deref())
    })
    .await?;
    let mut out = out;
    resolve_commits(&state, out.commits.iter_mut()).await?;
    Ok(Json(out))
}

#[derive(Deserialize, IntoParams)]
pub struct ReviewQuery {
    /// What to compare against: a branch, tag or sha. By default, where `head` left the default
    /// branch (their merge base); for a commit on the default branch itself, its parent.
    pub base: Option<String>,
    /// What to review: a branch, tag or sha.
    pub head: String,
}

/// Lorx Review of `head` against `base` (HAL-2269): findings ordered most severe first, and what
/// changed that other code can see. The same engine and report as `bit review --json` and the
/// CI `review` job; facts are cached by blob, so files reviewed before cost nothing.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/review",
    operation_id = "code_review",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), ReviewQuery),
    responses((status = 200, body = lorx_review::Report), (status = 404, body = ErrorBody))
)]
pub async fn review(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<ReviewQuery>,
) -> ApiResult<Json<lorx_review::Report>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let default = repo.default_branch.clone();
    let out = with_repo(&state, &repo, move |r| {
        let head = code::resolve(r, &default, Some(&q.head))?;
        let base = match q.base.as_deref() {
            Some(b) => Some(code::resolve(r, &default, Some(b))?),
            None => {
                let left = match code::resolve(r, &default, None) {
                    Ok(tip) => code::merge_base_of(r, tip, head)?,
                    Err(_) => None,
                };
                match left {
                    Some(m) if m != head => Some(m),
                    // On the default branch (or no shared history): against its parent.
                    _ => r
                        .find_commit(head)
                        .map_err(|e| CodeError::Git(e.to_string()))?
                        .parent_ids()
                        .next()
                        .map(|p| p.detach()),
                }
            }
        };
        crate::code_review::review(r, base, head)
    })
    .await?;
    Ok(Json(out))
}

/// Every built-in Lorx Review rule: what it looks for, its category and the most severe it
/// reports. From the engine itself, so it lists exactly what reviews can find.
#[utoipa::path(
    get,
    path = "/review/rules",
    operation_id = "code_review_rules",
    tag = "code",
    responses((status = 200, body = Vec<lorx_review::RuleInfo>))
)]
pub async fn review_rules() -> Json<Vec<lorx_review::RuleInfo>> {
    Json(lorx_review::rules())
}

/// Which commit last changed each line of a file.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/blame",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses((status = 200, body = BlameOut), (status = 404, body = ErrorBody))
)]
pub async fn blame(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Json<BlameOut>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let path = code::clean_path(q.path.as_deref())?;
    if path.is_empty() {
        return Err(CodeError::PathNotFound.into());
    }
    let default = repo.default_branch.clone();
    let out = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        code::blame(r, id, &path)
    })
    .await?;
    let mut out = out;
    resolve_commits(&state, out.commits.iter_mut()).await?;
    Ok(Json(out))
}

// ---- stats -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct LanguageShare {
    pub name: String,
    pub bytes: u64,
    /// Of all the bytes counted, to one decimal place.
    pub percent: f64,
}

#[derive(Serialize, ToSchema)]
pub struct RepoStats {
    /// The commit these describe: the tip of `ref` (the default branch by default).
    pub commit: String,
    pub commits: u64,
    pub branches: u64,
    pub tags: u64,
    /// By bytes, largest first; vendored, generated and lock files left out.
    pub languages: Vec<LanguageShare>,
}

/// Counts and the language breakdown, for the repository page.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/stats",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses((status = 200, body = RepoStats), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub async fn stats(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Json<RepoStats>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let default = repo.default_branch.clone();
    let (commit, branches, tags) = with_repo(&state, &repo, move |r| {
        let id = code::resolve(r, &default, q.r#ref.as_deref())?;
        let refs = r.references().map_err(|e| CodeError::Git(e.to_string()))?;
        let branches = refs.local_branches().map(|i| i.count() as u64).unwrap_or(0);
        let tags = refs.tags().map(|i| i.count() as u64).unwrap_or(0);
        Ok((id, branches, tags))
    })
    .await?;
    let key = commit.to_string();
    let cached = state.store.code_cache_get(&repo.id, "stats", &key).await?;
    let (commits, languages): (u64, Vec<(String, u64)>) =
        match cached.and_then(|v| serde_json::from_str(&v).ok()) {
            Some(v) => v,
            None => {
                let v = with_repo(&state, &repo, move |r| {
                    Ok((code::count_commits(r, commit)?, code::languages(r, commit)?))
                })
                .await?;
                if let Ok(s) = serde_json::to_string(&v) {
                    cache_put(&state, &repo.id, "stats", &key, &s).await;
                }
                v
            }
        };
    let total: u64 = languages.iter().map(|(_, b)| b).sum();
    Ok(Json(RepoStats {
        commit: key,
        commits,
        branches,
        tags,
        languages: languages
            .into_iter()
            .map(|(name, bytes)| LanguageShare {
                percent: if total == 0 {
                    0.0
                } else {
                    (bytes as f64 * 1000.0 / total as f64).round() / 10.0
                },
                name,
                bytes,
            })
            .collect(),
    }))
}

/// The `code_cache` kind for community files; bump the version when `community::find` or
/// `community::identify` changes what they would answer.
const COMMUNITY_CACHE: &str = "community.v2";

/// The repository's README, licence (named when it is one we know), contributing guide, code
/// of conduct and security policy, for its About panel. Each is looked for at the root, then in
/// `.github/`, then in `docs/`.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/community",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), AtRef),
    responses(
        (status = 200, body = crate::community::Community),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub async fn community(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<AtRef>,
) -> ApiResult<Json<crate::community::Community>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let default = repo.default_branch.clone();
    let commit = with_repo(&state, &repo, move |r| {
        code::resolve(r, &default, q.r#ref.as_deref())
    })
    .await?;
    // A commit's files never change: worked out once per commit. The kind carries the rules'
    // version, so better rules replace answers cached under older ones.
    let key = commit.to_string();
    if let Some(found) = state
        .store
        .code_cache_get(&repo.id, COMMUNITY_CACHE, &key)
        .await?
        .and_then(|v| serde_json::from_str(&v).ok())
    {
        return Ok(Json(found));
    }
    let found = with_repo(&state, &repo, move |r| crate::community::find(r, commit)).await?;
    if let Ok(s) = serde_json::to_string(&found) {
        cache_put(&state, &repo.id, COMMUNITY_CACHE, &key, &s).await;
    }
    Ok(Json(found))
}

/// Who signed each commit: the key lookups and email checks a blocking read cannot do.
pub(crate) async fn resolve_commits<'a>(
    state: &AppState,
    commits: impl IntoIterator<Item = &'a mut CommitOut>,
) -> ApiResult<()> {
    signatures::resolve(
        state,
        commits.into_iter().filter_map(|c| c.signature.as_mut()),
    )
    .await?;
    Ok(())
}
