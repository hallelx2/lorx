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
    /// Not text (or a submodule): resolve by taking a side (`take`) or deleting it.
    pub binary: bool,
    /// Too large to send inline: resolve by taking a side (`take`) or deleting it.
    pub too_large: bool,
    /// Its name is not valid UTF-8 (shown here with replacement characters): resolve it
    /// locally, not through the API.
    pub unresolvable_here: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Conflicts {
    /// The head and base the conflicts are for: pass them back when resolving.
    pub head_sha: String,
    pub base_sha: String,
    /// `clean`, `conflicts` or `unrelated`
    pub state: String,
    pub files: Vec<ConflictFile>,
    /// More files conflict than are listed (over 300); resolve locally.
    pub truncated: bool,
}

/// Conflicting files listed at most.
const MAX_FILES: usize = 300;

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

/// Whether a line is a conflict marker.
fn is_marker(l: &str) -> bool {
    l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ") || l == "<<<<<<<" || l == ">>>>>>>"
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

/// Merges the base into the head (in a quarantine: looking writes nothing into the
/// repository) and reads every conflicting file's sides.
async fn conflicts_of(
    state: &AppState,
    repo: &Repo,
    head: &str,
    base: &str,
) -> ApiResult<Conflicts> {
    let dir = state.data.repo(&repo.id);
    let quarantine = git::Quarantine::new(&dir, &state.data.tmp()).map_err(ApiError::internal)?;
    let merged = match git::merge_tree(&dir, head, base, Some(&quarantine)).await {
        Ok(m) => m,
        Err(git::GitError::Failed { stderr, .. }) if stderr.contains("unrelated histories") => {
            return Ok(Conflicts {
                head_sha: head.to_owned(),
                base_sha: base.to_owned(),
                state: "unrelated".into(),
                files: vec![],
                truncated: false,
            });
        }
        Err(e) => return Err(ApiError::internal(e)),
    };
    let truncated = merged.conflicts.len() > MAX_FILES;
    let mut files = Vec::new();
    for c in merged.conflicts.iter().take(MAX_FILES) {
        let mut binary = c.mode() == "160000";
        let mut too_large = false;
        let side = |s: &Option<(String, String)>| s.as_ref().map(|(_, oid)| oid.clone());
        let mut texts = Vec::new();
        let merged_spec = (!c.path_mangled).then(|| format!("{}:{}", merged.tree, c.path));
        for spec in [side(&c.base), side(&c.ours), side(&c.theirs), merged_spec] {
            let t = match spec {
                Some(spec) if !binary => {
                    match git::blob_bytes(&dir, &spec, Some(&quarantine)).await {
                        Ok(data) => {
                            let (t, b, l) = text(data);
                            binary |= b;
                            too_large |= l;
                            t
                        }
                        Err(_) => None,
                    }
                }
                _ => None,
            };
            texts.push(t);
        }
        let merged_t = texts.pop().flatten();
        let theirs = texts.pop().flatten();
        let ours = texts.pop().flatten();
        let base_t = texts.pop().flatten();
        files.push(ConflictFile {
            hunks: merged_t.as_deref().map(hunks).unwrap_or_default(),
            path: c.path.clone(),
            base: if binary { None } else { base_t },
            ours: if binary { None } else { ours },
            theirs: if binary { None } else { theirs },
            merged: if binary { None } else { merged_t },
            binary,
            too_large,
            unresolvable_here: c.path_mangled,
        });
    }
    Ok(Conflicts {
        head_sha: head.to_owned(),
        base_sha: base.to_owned(),
        state: if merged.conflicts.is_empty() {
            "clean"
        } else {
            "conflicts"
        }
        .into(),
        files,
        truncated,
    })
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
    Ok(Json(conflicts_of(&state, &repo, &head, &base).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ResolvedFile {
    pub path: String,
    /// The resolved text.
    pub content: Option<String>,
    /// Or keep one side as it is: `ours` (the head's), `theirs` (the base branch's) or
    /// `base` (the merge base's). For binary, large and submodule files.
    pub take: Option<String>,
    /// Or resolve by removing the file.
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
    operation_id = "cr_conflicts_resolve",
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
    // Not quarantined: the merged tree becomes part of the commit.
    let dir = state.data.repo(&repo.id);
    let merged = match git::merge_tree(&dir, &head, &base, None).await {
        Ok(m) => m,
        Err(git::GitError::Failed { stderr, .. }) if stderr.contains("unrelated histories") => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "unrelated",
                "The head and base share no history, so there is nothing to merge.",
            ));
        }
        Err(e) => return Err(ApiError::internal(e)),
    };
    if merged.conflicts.iter().any(|c| c.path_mangled) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "resolve_locally",
            "A conflicting file's name is not valid UTF-8: resolve these conflicts locally and push.",
        ));
    }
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
    let zero = "0".repeat(head.len());
    let mut entries = Vec::new();
    for f in &req.files {
        let c = merged
            .conflicts
            .iter()
            .find(|c| c.path == f.path)
            .expect("checked above");
        let chosen = [f.content.is_some(), f.take.is_some(), f.delete]
            .iter()
            .filter(|b| **b)
            .count();
        if chosen != 1 {
            return Err(ApiError::field(
                "files",
                &format!(
                    "{}: give its content, a side to take, or delete it.",
                    f.path
                ),
            ));
        }
        if f.delete {
            entries.push((f.path.clone(), "0".into(), zero.clone()));
        } else if let Some(side) = &f.take {
            let picked = match side.as_str() {
                "ours" => &c.ours,
                "theirs" => &c.theirs,
                "base" => &c.base,
                _ => {
                    return Err(ApiError::field(
                        "files",
                        &format!("{}: take ours, theirs or base.", f.path),
                    ));
                }
            };
            let Some((mode, oid)) = picked else {
                return Err(ApiError::field(
                    "files",
                    &format!("{}: that side has no such file; delete it instead.", f.path),
                ));
            };
            entries.push((f.path.clone(), mode.clone(), oid.clone()));
        } else if let Some(content) = &f.content {
            if c.mode() == "160000" {
                return Err(ApiError::field(
                    "files",
                    &format!("{} is a submodule: take a side.", f.path),
                ));
            }
            // Marker lines the sides themselves contain are the file's own text.
            let mut own = std::collections::HashSet::new();
            for side in [&c.base, &c.ours, &c.theirs].into_iter().flatten() {
                if let Ok(data) = git::blob_bytes(&dir, &side.1, None).await {
                    for l in String::from_utf8_lossy(&data).lines() {
                        own.insert(l.to_owned());
                    }
                }
            }
            if content.lines().any(|l| is_marker(l) && !own.contains(l)) {
                return Err(ApiError::field(
                    "files",
                    &format!("{} still has conflict markers in it.", f.path),
                ));
            }
            let blob = git::write_blob(&dir, content.as_bytes())
                .await
                .map_err(ApiError::internal)?;
            entries.push((f.path.clone(), c.mode().to_owned(), blob));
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
        // A push to the head by the one resolving: every rule on the head branch applies.
        false,
    )
    .await?
    {
        Ok(()) => {}
        Err(crate::hooks::MoveRefused::Moved(why)) => {
            return Err(ApiError::new(StatusCode::CONFLICT, "moved", why));
        }
        Err(crate::hooks::MoveRefused::Rule(why)) => {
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
        assert!(merged.lines().any(is_marker));
        assert!(
            !"a\n=======\nb\n".lines().any(is_marker),
            "a lone separator is text"
        );
    }
}
