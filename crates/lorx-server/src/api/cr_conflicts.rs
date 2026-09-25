//! Conflicts on change requests, and resolving them (HAL-1497).
//!
//! Merging a request's base into its head, as `git merge` would (with no working tree): the
//! files that conflict, each with the merge base's, the head's and the base branch's text, the
//! merged text with diff3 markers, and its conflicting hunks. Resolving takes the resolved text
//! of every conflicting file and writes a merge commit (the base into the head) on the head
//! branch, authored by the one resolving, as a push of theirs would be: branch rules apply, the
//! push is recorded, and the request then follows it like any push. It is refused when either
//! branch moved since the conflicts were read.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use lorx_core::{Actor, Repo};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{code::with_repo, repos::load};
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    code::CodeError,
    error::{ApiError, ApiResult, ErrorBody},
    git,
    state::AppState,
};

/// Texts larger than this are not sent inline (the file is marked `too_large`).
const MAX_TEXT: usize = 1024 * 1024;

#[derive(Debug, Serialize, ToSchema)]
pub struct ConflictHunk {
    /// Where the hunk starts in `merged`, 1-based.
    pub line: u32,
    /// The head's lines.
    pub ours: Vec<String>,
    /// The merge base's lines.
    pub base: Vec<String>,
    /// The base branch's lines.
    pub theirs: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConflictFile {
    pub path: String,
    /// The merge base's text (absent if the file was added on both sides).
    pub base: Option<String>,
    /// The head's text (absent if the head deleted it).
    pub ours: Option<String>,
    /// The base branch's text (absent if the base branch deleted it).
    pub theirs: Option<String>,
    /// The merged text with diff3 markers, as `git merge` leaves it.
    pub merged: Option<String>,
    pub hunks: Vec<ConflictHunk>,
    /// Not text: resolve by choosing a side (`content` of that side, or `delete`).
    pub binary: bool,
    /// Too large to send inline.
    pub too_large: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Conflicts {
    /// The head and base the conflicts are for: pass them back when resolving.
    pub head_sha: String,
    pub base_sha: String,
    /// `clean`, `conflicts` or `unrelated`
    pub state: String,
    pub files: Vec<ConflictFile>,
}

fn text(data: Vec<u8>) -> (Option<String>, bool, bool) {
    if data.len() > MAX_TEXT {
        return (None, false, true);
    }
    if data.contains(&0) {
        return (None, true, false);
    }
    match String::from_utf8(data) {
        Ok(s) => (Some(s), false, false),
        Err(_) => (None, true, false),
    }
}

/// The conflicting hunks of a file with diff3 markers.
fn hunks(merged: &str) -> Vec<ConflictHunk> {
    #[derive(PartialEq)]
    enum In {
        Outside,
        Ours,
        Base,
        Theirs,
    }
    let mut out = Vec::new();
    let mut at = In::Outside;
    let mut cur = ConflictHunk {
        line: 0,
        ours: vec![],
        base: vec![],
        theirs: vec![],
    };
    for (i, line) in merged.lines().enumerate() {
        match at {
            In::Outside if line.starts_with("<<<<<<< ") || line == "<<<<<<<" => {
                cur = ConflictHunk {
                    line: i as u32 + 1,
                    ours: vec![],
                    base: vec![],
                    theirs: vec![],
                };
                at = In::Ours;
            }
            In::Ours if line.starts_with("||||||| ") || line == "|||||||" => at = In::Base,
            In::Ours | In::Base if line == "=======" => at = In::Theirs,
            In::Theirs if line.starts_with(">>>>>>> ") || line == ">>>>>>>" => {
                out.push(std::mem::replace(
                    &mut cur,
                    ConflictHunk {
                        line: 0,
                        ours: vec![],
                        base: vec![],
                        theirs: vec![],
                    },
                ));
                at = In::Outside;
            }
            In::Ours => cur.ours.push(line.to_owned()),
            In::Base => cur.base.push(line.to_owned()),
            In::Theirs => cur.theirs.push(line.to_owned()),
            In::Outside => {}
        }
    }
    out
}

/// Whether text still has conflict markers in it.
fn has_markers(text: &str) -> bool {
    text.lines().any(|l| {
        l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ") || l == "<<<<<<<" || l == ">>>>>>>"
    })
}

/// Where the request's branches are now: its head and base tips.
async fn tips(
    state: &AppState,
    repo: &Repo,
    head: &str,
    base: &str,
) -> ApiResult<(String, String)> {
    let (h, b) = (head.to_owned(), base.to_owned());
    let (ht, bt) = with_repo(state, repo, move |r| {
        Ok((
            crate::code::branch_tip(r, &h)?,
            crate::code::branch_tip(r, &b)?,
        ))
    })
    .await?;
    match (ht, bt) {
        (Some(h), Some(b)) => Ok((h.to_string(), b.to_string())),
        _ => Err(ApiError::new(
            StatusCode::CONFLICT,
            "branch_missing",
            "The head or base branch is gone: restore it to resolve conflicts.",
        )),
    }
}

async fn conflicts_of(
    state: &AppState,
    repo: &Repo,
    head: &str,
    base: &str,
) -> ApiResult<(Conflicts, Option<git::MergeTree>)> {
    let dir = state.data.repo(&repo.id);
    let merged = match git::merge_tree(&dir, head, base).await {
        Ok(m) => m,
        Err(git::GitError::Failed { stderr, .. }) if stderr.contains("unrelated histories") => {
            return Ok((
                Conflicts {
                    head_sha: head.to_owned(),
                    base_sha: base.to_owned(),
                    state: "unrelated".into(),
                    files: vec![],
                },
                None,
            ));
        }
        Err(e) => return Err(ApiError::internal(e)),
    };
    let tree = merged.tree.clone();
    let list = merged.conflicts.clone();
    let files = with_repo(state, repo, move |r| {
        let blob = |id: &Option<String>| -> Result<Option<Vec<u8>>, CodeError> {
            let Some(id) = id else { return Ok(None) };
            let oid = gix::ObjectId::from_hex(id.as_bytes())
                .map_err(|e| CodeError::Git(e.to_string()))?;
            Ok(Some(
                r.find_blob(oid)
                    .map_err(|e| CodeError::Git(e.to_string()))?
                    .detach()
                    .data,
            ))
        };
        let merged_tree =
            gix::ObjectId::from_hex(tree.as_bytes()).map_err(|e| CodeError::Git(e.to_string()))?;
        let root = r
            .find_tree(merged_tree)
            .map_err(|e| CodeError::Git(e.to_string()))?;
        let mut files = Vec::new();
        for c in &list {
            crate::code::budget::check()?;
            let mut binary = false;
            let mut too_large = false;
            let mut read = |data: Option<Vec<u8>>| {
                data.and_then(|d| {
                    let (t, b, l) = text(d);
                    binary |= b;
                    too_large |= l;
                    t
                })
            };
            let base = read(blob(&c.base)?);
            let ours = read(blob(&c.ours)?);
            let theirs = read(blob(&c.theirs)?);
            let merged_blob = root
                .lookup_entry_by_path(&c.path)
                .map_err(|e| CodeError::Git(e.to_string()))?
                .map(|e| e.object_id().to_string());
            let merged = read(blob(&merged_blob)?);
            files.push(ConflictFile {
                hunks: merged.as_deref().map(hunks).unwrap_or_default(),
                path: c.path.clone(),
                base,
                ours,
                theirs,
                merged,
                binary,
                too_large,
            });
        }
        Ok(files)
    })
    .await?;
    Ok((
        Conflicts {
            head_sha: head.to_owned(),
            base_sha: base.to_owned(),
            state: if files.is_empty() {
                "clean"
            } else {
                "conflicts"
            }
            .into(),
            files,
        },
        Some(merged),
    ))
}

async fn readable(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
) -> ApiResult<Repo> {
    let repo = load(
        state,
        principal,
        owner,
        name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    permit(principal, Action::Read(Area::Code), &Resource::Repo(&repo))
        .map_err(|d| d.into_error("this repository's code"))?;
    Ok(repo)
}

/// What conflicts merging the request's base into its head: each file with its three texts,
/// the merged text with markers, and its hunks.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/crs/{number}/conflicts",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = Conflicts), (status = 404, body = ErrorBody), (status = 409, description = "`branch_missing`", body = ErrorBody))
)]
pub async fn conflicts(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<Conflicts>> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    let cr = state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))?;
    let (head, base) = tips(&state, &repo, &cr.head_ref, &cr.base_ref).await?;
    Ok(Json(conflicts_of(&state, &repo, &head, &base).await?.0))
}

#[derive(Deserialize, ToSchema)]
pub struct ResolvedFile {
    pub path: String,
    /// The resolved text. Absent with `delete`.
    pub content: Option<String>,
    /// Resolve by removing the file.
    #[serde(default)]
    pub delete: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ResolveRequest {
    /// The head and base the resolution was made against (from `GET …/conflicts`).
    pub head_sha: String,
    pub base_sha: String,
    /// Every conflicting file, resolved.
    pub files: Vec<ResolvedFile>,
    /// The merge commit's message; one naming the resolved files by default.
    pub message: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Resolved {
    /// The merge commit, now the head.
    pub commit: String,
}

/// Resolves the conflicts: a merge commit of the base into the head with the resolved files,
/// on the head branch.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/resolve",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = ResolveRequest,
    responses(
        (status = 201, body = Resolved),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`moved` (a branch moved since: resolve again), `change_request_closed`, `branch_missing`, `refused` (a branch rule)", body = ErrorBody),
        (status = 422, description = "A conflicting file is left unresolved, a file is named that does not conflict, or conflict markers remain", body = ErrorBody),
    )
)]
pub async fn resolve(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<ResolveRequest>,
) -> ApiResult<(StatusCode, Json<Resolved>)> {
    let repo = readable(&state, &principal, &owner, &name).await?;
    // It moves the head branch: that needs write access to the code.
    permit(
        &principal,
        Action::Write(Area::Code),
        &Resource::Repo(&repo),
    )
    .map_err(|d| d.into_error("this repository's code"))?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let cr = state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))?;
    if !cr.state.is_open() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "change_request_closed",
            "Only an open change request's conflicts can be resolved.",
        ));
    }
    let (head, base) = tips(&state, &repo, &cr.head_ref, &cr.base_ref).await?;
    if head != req.head_sha || base != req.base_sha {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "moved",
            "A branch moved since these conflicts were read. Load them again and resolve the new state.",
        ));
    }
    let (_, merged) = conflicts_of(&state, &repo, &head, &base).await?;
    let Some(merged) = merged else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "unrelated",
            "The head and base share no history, so there is nothing to merge.",
        ));
    };
    // Exactly the conflicting files, each resolved, no markers left.
    let wanted: std::collections::BTreeSet<&str> =
        merged.conflicts.iter().map(|c| c.path.as_str()).collect();
    let given: std::collections::BTreeSet<&str> =
        req.files.iter().map(|f| f.path.as_str()).collect();
    if wanted.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "no_conflicts",
            "Nothing conflicts: the change request merges as it is.",
        ));
    }
    let missing: Vec<&str> = wanted.difference(&given).copied().collect();
    let extra: Vec<&str> = given.difference(&wanted).copied().collect();
    if !missing.is_empty() || !extra.is_empty() || given.len() != req.files.len() {
        let mut msg = String::new();
        if !missing.is_empty() {
            msg.push_str(&format!("Still to resolve: {}. ", missing.join(", ")));
        }
        if !extra.is_empty() {
            msg.push_str(&format!("Not in conflict: {}. ", extra.join(", ")));
        }
        if given.len() != req.files.len() {
            msg.push_str("A file is named twice.");
        }
        return Err(ApiError::field("files", msg.trim()));
    }
    for f in &req.files {
        match (&f.content, f.delete) {
            (Some(c), false) if has_markers(c) => {
                return Err(ApiError::field(
                    "files",
                    &format!("{} still has conflict markers in it.", f.path),
                ));
            }
            (Some(_), false) | (None, true) => {}
            _ => {
                return Err(ApiError::field(
                    "files",
                    &format!("{}: give its content, or delete it.", f.path),
                ));
            }
        }
    }
    // The merged tree with the resolved files, then the merge commit.
    let dir = state.data.repo(&repo.id);
    let zero = "0".repeat(head.len());
    let mut entries = Vec::new();
    for f in &req.files {
        let mode = merged
            .conflicts
            .iter()
            .find(|c| c.path == f.path)
            .map(|c| c.mode.clone())
            .unwrap_or_else(|| "100644".into());
        match &f.content {
            Some(c) if !f.delete => {
                let blob = git::write_blob(&dir, c.as_bytes())
                    .await
                    .map_err(ApiError::internal)?;
                entries.push((f.path.clone(), mode, blob));
            }
            _ => entries.push((f.path.clone(), "0".into(), zero.clone())),
        }
    }
    let tree = git::replace_in_tree(&dir, &state.data.tmp(), &merged.tree, &entries)
        .await
        .map_err(ApiError::internal)?;
    let message = req.message.clone().unwrap_or_else(|| {
        format!(
            "Merge {} into {}\n\nResolved conflicts in:\n{}\n",
            cr.base_ref,
            cr.head_ref,
            req.files
                .iter()
                .map(|f| format!("  {}", f.path))
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    let email = crate::repos::noreply_email(&state, &user.username);
    let commit = git::commit_tree(
        &dir,
        &tree,
        &[&head, &base],
        &message,
        &git::Ident {
            name: &user.username,
            email: &email,
        },
    )
    .await
    .map_err(ApiError::internal)?;
    match crate::hooks::server_move_branch(
        &state,
        &repo,
        &principal,
        &cr.head_ref,
        &head,
        &commit,
        true,
    )
    .await?
    {
        Ok(()) => {}
        Err(why) => {
            return Err(ApiError::new(StatusCode::CONFLICT, "refused", why));
        }
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.resolve",
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "number": cr.number, "commit": commit, "files": req.files.iter().map(|f| &f.path).collect::<Vec<_>>() }),
    )
    .await;
    Ok((StatusCode::CREATED, Json(Resolved { commit })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff3_hunks_are_read() {
        let merged = "a\n<<<<<<< ours\nX\n||||||| base\nb\n=======\nY\nZ\n>>>>>>> theirs\nc\n";
        let h = hunks(merged);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].line, 2);
        assert_eq!(h[0].ours, ["X"]);
        assert_eq!(h[0].base, ["b"]);
        assert_eq!(h[0].theirs, ["Y", "Z"]);
        assert!(has_markers(merged));
        assert!(!has_markers("a\n=======\nb\n"), "a lone separator is text");
    }
}
