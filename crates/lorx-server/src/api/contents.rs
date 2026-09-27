//! Writing a file from the web (HAL-1638): one file created, changed or removed as a commit on a
//! branch, the way a push would make it. The branch moves through `hooks::server_move_branch`, so
//! its rules apply (one that requires change requests refuses) and the push is recorded like any
//! other: activity, contributions and actions all see it.
//!
//! Optimistic, like an editor should be: an edit names the blob it was made against (`sha`), and
//! is refused if the file has changed since, rather than overwriting someone else's work.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::Engine;
use lorx_core::{Actor, Repo, ZERO_OID};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::repos::load;
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    state::AppState,
};

/// The largest file written through the API. Larger files are pushed with git.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// The tree git starts from when a branch has no commits yet.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Deserialize, ToSchema)]
pub struct PutFileRequest {
    /// From the repository's root: `README.md`, `docs/setup.md`.
    pub path: String,
    /// The repository's default branch if left out. It must exist, unless the repository is
    /// empty and this is its default branch: then this is the first commit.
    pub branch: Option<String>,
    /// The file's new contents.
    pub content: String,
    /// `utf-8` (the default) or `base64`.
    pub encoding: Option<String>,
    /// The blob this edit was made against, from `GET …/blob`. Leave it out to create a file;
    /// it is refused if the file already exists.
    pub sha: Option<String>,
    /// The commit message; `Create {path}` or `Update {path}` by default.
    pub message: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct DeleteFileRequest {
    pub path: String,
    pub branch: Option<String>,
    /// The blob being removed: refused if the file has changed since.
    pub sha: String,
    /// `Delete {path}` by default.
    pub message: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct FileWritten {
    pub path: String,
    pub branch: String,
    /// The new commit, now the branch's tip.
    pub commit: String,
    /// The file's blob; absent when it was deleted.
    pub sha: Option<String>,
}

fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

/// A path a file can be written at: relative, plain segments, nothing git keeps for itself.
fn check_path(path: &str) -> ApiResult<()> {
    let bad = |why: &str| Err(ApiError::field("path", why));
    if path.is_empty() {
        return bad("Name the file.");
    }
    if path.len() > 4096 {
        return bad("That path is too long.");
    }
    if path.starts_with('/') || path.ends_with('/') {
        return bad(
            "A path is relative to the repository's root and names a file, like docs/setup.md.",
        );
    }
    if path.chars().any(|c| c.is_control()) {
        return bad("A path can't contain control characters or line breaks.");
    }
    for segment in path.split('/') {
        if segment.is_empty() {
            return bad("A path can't have an empty part (//).");
        }
        if segment == "." || segment == ".." {
            return bad("A path can't contain . or .. parts.");
        }
        if segment.contains(':') || segment.contains('\\') {
            return bad("A path can't contain : or \\.");
        }
        if git_reserved(segment) {
            return bad(
                "That name is reserved by git (.git, .gitmodules, or a name some systems read as one).",
            );
        }
    }
    Ok(())
}

/// Whether a path part is one git keeps for itself on some system: `.git` or `.gitmodules`
/// however it is spelled (macOS ignores some invisible characters in names, Windows trailing
/// dots and spaces, case everywhere) or a Windows short name for one (`GIT~1`). Git refuses these
/// in pushes; this API writes trees itself, so it refuses them too.
fn git_reserved(segment: &str) -> bool {
    // Code points HFS+ ignores in names (git's is_hfs_dotgit).
    let ignorable = |c: char| matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}');
    let plain: String = segment.chars().filter(|c| !ignorable(*c)).collect();
    let trimmed = plain.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    if trimmed == ".git" || trimmed == ".gitmodules" {
        return true;
    }
    // 8.3 short names: git~1 for .git, gi7eba~1 for .gitmodules (git's is_ntfs_dotgit).
    let short = |prefix: &str| {
        trimmed
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix('~'))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    short("git") || short("gi7eba")
}

/// The repository, if the principal may write its code.
async fn writable(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
) -> ApiResult<Repo> {
    let repo = load(state, principal, owner, name, Action::Read(Area::Code)).await?;
    permit(principal, Action::Write(Area::Code), &Resource::Repo(&repo))
        .map_err(|d| d.into_error("this repository's code"))?;
    Ok(repo)
}

/// The branch's tip, or none if the branch may be born by this write (an empty repository's
/// default branch).
async fn tip(state: &AppState, repo: &Repo, branch: &str) -> ApiResult<Option<String>> {
    if !git::valid_branch_name(branch).await {
        return Err(ApiError::field("branch", "That isn't a valid branch name."));
    }
    let dir = state.data.repo(&repo.id);
    let refs = git::list_refs(&dir).await.map_err(ApiError::internal)?;
    if let Some(sha) = refs.get(&format!("refs/heads/{branch}")) {
        return Ok(Some(sha.clone()));
    }
    let heads = refs.keys().any(|r| r.starts_with("refs/heads/"));
    if !heads && branch == repo.default_branch {
        return Ok(None);
    }
    Err(ApiError::new(
        StatusCode::NOT_FOUND,
        "branch_missing",
        format!("There is no branch {branch}."),
    ))
}

/// Refuses a path whose parent directories are files, or that is itself a directory.
async fn check_place(
    dir: &std::path::Path,
    tip: &str,
    path: &str,
) -> ApiResult<Option<git::TreeEntry>> {
    let parts: Vec<&str> = path.split('/').collect();
    for i in 1..parts.len() {
        let parent = parts[..i].join("/");
        if let Some(e) = git::entry_at(dir, tip, &parent)
            .await
            .map_err(ApiError::internal)?
            && e.kind != "tree"
        {
            return Err(ApiError::field(
                "path",
                &format!("{parent} is a file, so nothing can go inside it."),
            ));
        }
    }
    let here = git::entry_at(dir, tip, path)
        .await
        .map_err(ApiError::internal)?;
    match &here {
        Some(e) if e.kind == "tree" => {
            Err(ApiError::field("path", &format!("{path} is a directory.")))
        }
        Some(e) if e.kind == "commit" => {
            Err(ApiError::field("path", &format!("{path} is a submodule.")))
        }
        _ => Ok(here),
    }
}

/// Commits `entries` onto the branch as the principal and moves it: the commit, or why not.
#[allow(clippy::too_many_arguments)]
async fn commit_and_move(
    state: &AppState,
    principal: &Principal,
    repo: &Repo,
    branch: &str,
    tip: Option<&str>,
    entries: &[(String, String, String)],
    message: &str,
) -> ApiResult<String> {
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let dir = state.data.repo(&repo.id);
    let base_tree = match tip {
        Some(t) => git::rev_parse(&dir, &format!("{t}^{{tree}}"))
            .await
            .map_err(ApiError::internal)?,
        None => EMPTY_TREE.to_owned(),
    };
    let tree = git::replace_in_tree(&dir, &state.data.tmp(), &base_tree, entries)
        .await
        .map_err(ApiError::internal)?;
    // git drops a path it won't take without failing: check the tree holds what was asked, so
    // a refusal is never mistaken for "unchanged" or committed as an empty tree.
    for (path, mode, oid) in entries {
        let got = git::entry_at(&dir, &tree, path)
            .await
            .map_err(ApiError::internal)?;
        let wanted = if mode == "0" { None } else { Some(oid) };
        if got.as_ref().map(|e| &e.oid) != wanted {
            return Err(ApiError::field(
                "path",
                &format!("git won't store a file at {path}: choose another name."),
            ));
        }
    }
    if tip.is_some() && tree == base_tree {
        return Err(conflict(
            "unchanged",
            "The file already has these contents: there is nothing to commit.",
        ));
    }
    let email = crate::repos::noreply_email(state, &user.username);
    let parents: Vec<&str> = tip.into_iter().collect();
    let commit = git::commit_tree(
        &dir,
        &tree,
        &parents,
        message,
        &git::Ident {
            name: &user.username,
            email: &email,
        },
    )
    .await
    .map_err(ApiError::internal)?;
    let old = tip.unwrap_or(ZERO_OID);
    match crate::hooks::server_move_branch(state, repo, principal, branch, old, &commit, false)
        .await?
    {
        Ok(()) => Ok(commit),
        Err(crate::hooks::MoveRefused::Moved(why)) => Err(conflict("moved", why)),
        Err(crate::hooks::MoveRefused::Rule(why)) => Err(conflict("refused", why)),
    }
}

/// Creates or updates one file as a commit on a branch. Branch rules apply; a branch that
/// requires change requests refuses.
#[utoipa::path(
    put,
    path = "/repos/{owner}/{repo}/contents",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = PutFileRequest,
    responses(
        (status = 201, description = "Created", body = FileWritten),
        (status = 200, description = "Updated", body = FileWritten),
        (status = 403, body = ErrorBody),
        (status = 404, description = "No such repository, or `branch_missing`", body = ErrorBody),
        (status = 409, description = "`exists` (creating a file that is there), `stale` (it changed since `sha`), `gone` (it was removed since), `unchanged`, `moved` (the branch moved: try again), `refused` (a branch rule)", body = ErrorBody),
        (status = 413, description = "Larger than 1 MiB: push it with git", body = ErrorBody),
        (status = 422, description = "A bad path, branch, encoding or content", body = ErrorBody),
    )
)]
pub async fn put(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<PutFileRequest>,
) -> ApiResult<(StatusCode, Json<FileWritten>)> {
    let repo = writable(&state, &principal, &owner, &name).await?;
    check_path(&req.path)?;
    let bytes = match req.encoding.as_deref().unwrap_or("utf-8") {
        "utf-8" | "utf8" => req.content.clone().into_bytes(),
        "base64" => base64::engine::general_purpose::STANDARD
            .decode(req.content.trim())
            .map_err(|_| ApiError::field("content", "That isn't valid base64."))?,
        _ => return Err(ApiError::field("encoding", "Use utf-8 or base64.")),
    };
    if bytes.len() > MAX_FILE_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "Files over 1 MiB are pushed with git, not written through the API.",
        ));
    }
    let branch = req
        .branch
        .clone()
        .unwrap_or_else(|| repo.default_branch.clone());
    let dir = state.data.repo(&repo.id);
    let tip = tip(&state, &repo, &branch).await?;
    let existing = match &tip {
        Some(t) => check_place(&dir, t, &req.path).await?,
        None => None,
    };
    match (&existing, &req.sha) {
        (Some(_), None) => {
            return Err(conflict(
                "exists",
                format!(
                    "{} already exists on {branch}. Open it to edit it.",
                    req.path
                ),
            ));
        }
        (None, Some(_)) => {
            return Err(conflict(
                "gone",
                format!(
                    "{} was removed from {branch} since you opened it.",
                    req.path
                ),
            ));
        }
        (Some(e), Some(sha)) if &e.oid != sha => {
            return Err(conflict(
                "stale",
                format!(
                    "{} changed on {branch} since you opened it. Reload it and make your edit again.",
                    req.path
                ),
            ));
        }
        _ => {}
    }
    let blob = git::write_blob(&dir, &bytes)
        .await
        .map_err(ApiError::internal)?;
    if existing.as_ref().is_some_and(|e| e.mode == "120000") {
        return Err(ApiError::field(
            "path",
            &format!("{} is a symbolic link: change it with git.", req.path),
        ));
    }
    // An edit keeps the file's mode (executable, say); a new file is a plain one.
    let mode = existing
        .as_ref()
        .filter(|e| e.mode == "100755" || e.mode == "100644")
        .map_or("100644", |e| e.mode.as_str())
        .to_owned();
    let created = existing.is_none();
    let message = req
        .message
        .clone()
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("{} {}", if created { "Create" } else { "Update" }, req.path));
    let commit = commit_and_move(
        &state,
        &principal,
        &repo,
        &branch,
        tip.as_deref(),
        &[(req.path.clone(), mode, blob.clone())],
        &message,
    )
    .await?;
    let actor = principal
        .user()
        .map(|u| Actor::User { id: u.id.clone() })
        .unwrap_or(Actor::System);
    audit::record_after(
        &state,
        &ctx,
        actor,
        if created { "repo.file.create" } else { "repo.file.update" },
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "branch": branch, "path": req.path, "commit": commit }),
    )
    .await;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(FileWritten {
            path: req.path,
            branch,
            commit,
            sha: Some(blob),
        }),
    ))
}

/// Removes one file as a commit on a branch. Branch rules apply.
#[utoipa::path(
    operation_id = "contents_delete",
    delete,
    path = "/repos/{owner}/{repo}/contents",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = DeleteFileRequest,
    responses(
        (status = 200, body = FileWritten),
        (status = 403, body = ErrorBody),
        (status = 404, description = "No such repository, `branch_missing`, or `not_found` (no such file)", body = ErrorBody),
        (status = 409, description = "`stale` (it changed since `sha`), `moved`, `refused` (a branch rule)", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<DeleteFileRequest>,
) -> ApiResult<Json<FileWritten>> {
    let repo = writable(&state, &principal, &owner, &name).await?;
    check_path(&req.path)?;
    let branch = req
        .branch
        .clone()
        .unwrap_or_else(|| repo.default_branch.clone());
    let dir = state.data.repo(&repo.id);
    let Some(tip) = tip(&state, &repo, &branch).await? else {
        return Err(ApiError::not_found("There is no such file."));
    };
    let Some(existing) = check_place(&dir, &tip, &req.path).await? else {
        return Err(ApiError::not_found("There is no such file."));
    };
    if existing.oid != req.sha {
        return Err(conflict(
            "stale",
            format!(
                "{} changed on {branch} since you opened it. Reload it before removing it.",
                req.path
            ),
        ));
    }
    let message = req
        .message
        .clone()
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("Delete {}", req.path));
    // Mode 0 with the zero id removes the entry.
    let commit = commit_and_move(
        &state,
        &principal,
        &repo,
        &branch,
        Some(&tip),
        &[(req.path.clone(), "0".to_owned(), ZERO_OID.to_owned())],
        &message,
    )
    .await?;
    let actor = principal
        .user()
        .map(|u| Actor::User { id: u.id.clone() })
        .unwrap_or(Actor::System);
    audit::record_after(
        &state,
        &ctx,
        actor,
        "repo.file.delete",
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "branch": branch, "path": req.path, "commit": commit }),
    )
    .await;
    Ok(Json(FileWritten {
        path: req.path,
        branch,
        commit,
        sha: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_plain_and_relative() {
        for ok in [
            "README.md",
            "docs/setup.md",
            ".lorx/actions/ci.yml",
            "a b/c.txt",
            ".gitignore",
        ] {
            assert!(check_path(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "docs/",
            "a//b",
            "./a",
            "a/../b",
            "..",
            ".git/config",
            "x/.GIT/y",
            "a\nb",
            "a\tb",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
        assert!(check_path(&"a".repeat(5000)).is_err());
    }

    #[test]
    fn names_some_system_reads_as_git_are_refused() {
        for bad in [
            ".git\u{200c}/hooks/post-checkout",
            "x/.gi\u{feff}t/config",
            "GIT~1/config",
            "git~12",
            ".git./x",
            ".git /y",
            ".GITMODULES",
            ".gitmodules.",
            "GI7EBA~1",
            "a:b",
            "a\\b",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
        for ok in [
            ".github/workflows/ci.yml",
            ".gitignore",
            ".gitattributes",
            "git~x",
            "legit~1",
            "digit",
        ] {
            assert!(check_path(ok).is_ok(), "{ok:?}");
        }
    }
}
