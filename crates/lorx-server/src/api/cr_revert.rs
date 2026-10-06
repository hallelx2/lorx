//! Reverting a merged change request (HAL-1499): a new branch off the base with one commit that
//! takes back what the merge brought in, and a change request from it ("Opened #46 to revert
//! #42").
//!
//! What the merge brought in is recorded when it merges: for a merge the server made, the
//! base's move from just before it to its result; for a merge by push, the request's own
//! change, from where the head left the base to the head. The revert is a three-way merge of
//! the base as it is now with that diff taken back: `git revert -m1` of a merge commit, `git
//! revert` of a squash, and of a rebased range as a whole. Later changes to the same lines make
//! it conflict, and it says where.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use lorx_core::{Actor, Event};
use lorx_db::{CrState, NewEvent};
use serde::Deserialize;
use utoipa::ToSchema;

use super::{
    change_requests::{CrDetail, check_title, detail, find, open_request},
    code::with_repo,
    repos::load,
};
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    hooks::MoveRefused,
    state::AppState,
};

#[derive(Deserialize, ToSchema, Default)]
pub struct RevertRequest {
    /// The new request's title: `Revert "<title>"` by default.
    pub title: Option<String>,
    /// Said after "Reverts #n.".
    pub body: Option<String>,
    /// Open it as a draft.
    #[serde(default)]
    pub draft: bool,
}

fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

/// How many `revert-<n>-<sha>` names to try before giving up on a free one.
const NAME_TRIES: usize = 20;

/// Opens a change request that reverts a merged one.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/revert",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = RevertRequest,
    responses(
        (status = 201, body = CrDetail),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`not_merged`, `revert_unknown` (merged before Lorx recorded what merges bring in, other than by a merge commit), `branch_missing` (the base is gone), `revert_conflicts` (with the files), `nothing_to_revert` (the base no longer holds it), `refused` (a branch rule), `moved`", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn revert(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<RevertRequest>,
) -> ApiResult<(StatusCode, Json<CrDetail>)> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    // It pushes a branch.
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
    // Checked before anything is pushed, so a bad title leaves no branch behind.
    if let Some(t) = req.title.as_deref().filter(|t| !t.trim().is_empty()) {
        check_title(t.trim())?;
    }
    let original = find(&state, &repo, number).await?;
    let (CrState::Merged, Some(after)) = (original.state, original.merge_sha.clone()) else {
        return Err(conflict(
            "not_merged",
            "Only a merged change request can be reverted.",
        ));
    };
    let dir = state.data.repo(&repo.id);
    // What the merge brought in. For merges recorded before that was kept, only a merge
    // commit says so itself (its first parent is the base before it); anything else would be
    // a guess, and a revert that takes back part of a change is worse than none.
    let (from, to) = match original.merged_change.clone() {
        Some(change) => change,
        None => {
            let parents = git::rev_parse(&dir, &format!("{after}^2")).await.is_ok();
            let first = git::rev_parse(&dir, &format!("{after}^1")).await;
            match (parents, first) {
                (true, Ok(first)) => (first, after.clone()),
                _ => {
                    return Err(conflict(
                        "revert_unknown",
                        "What this merge brought in was not recorded. Revert it locally.",
                    ));
                }
            }
        }
    };
    let br = original.base_ref.clone();
    let Some(base) = with_repo(&state, &repo, move |r| crate::code::branch_tip(r, &br)).await?
    else {
        return Err(conflict(
            "branch_missing",
            format!(
                "{} is gone: restore it to revert into it.",
                original.base_ref
            ),
        ));
    };
    let base = base.to_string();
    let merged = git::merge_tree_from(&dir, Some(&to), &base, &from, None)
        .await
        .map_err(ApiError::internal)?;
    if !merged.conflicts.is_empty() {
        let files: Vec<String> = merged.conflicts.iter().map(|c| c.path.clone()).collect();
        return Err(conflict(
            "revert_conflicts",
            format!(
                "Later changes to {} touch the same lines, in: {}. Revert it locally.",
                original.base_ref,
                files.join(", ")
            ),
        )
        .with_field("files", &files.join("\n")));
    }
    let base_tree = git::rev_parse(&dir, &format!("{base}^{{tree}}"))
        .await
        .map_err(ApiError::internal)?;
    if merged.tree == base_tree {
        return Err(conflict(
            "nothing_to_revert",
            format!(
                "{} no longer holds what #{number} brought in.",
                original.base_ref
            ),
        ));
    }
    let email = crate::repos::noreply_email(&state, &user.username);
    let me = git::Ident {
        name: &user.username,
        email: &email,
    };
    let message = format!(
        "Revert \"{}\" (#{number})\n\nThis reverts change request #{number}, merged as {after}.\n",
        original.title
    );
    let commit = git::commit_tree(&dir, &merged.tree, &[&base], &message, &me)
        .await
        .map_err(ApiError::internal)?;
    // A branch nobody has yet.
    let stem = format!("revert-{number}-{}", &after[..7.min(after.len())]);
    let mut branch = None;
    for i in 1..=NAME_TRIES {
        let candidate = if i == 1 {
            stem.clone()
        } else {
            format!("{stem}-{i}")
        };
        let c = candidate.clone();
        if with_repo(&state, &repo, move |r| crate::code::branch_tip(r, &c))
            .await?
            .is_none()
        {
            branch = Some(candidate);
            break;
        }
    }
    let Some(branch) = branch else {
        return Err(conflict(
            "moved",
            format!(
                "Branches {stem} to {stem}-{NAME_TRIES} are all taken. Delete some, or revert locally."
            ),
        ));
    };
    let zero = "0".repeat(commit.len());
    match crate::hooks::server_move_branch(
        &state, &repo, &principal, &branch, &zero, &commit, false,
    )
    .await?
    {
        Ok(()) => {}
        Err(MoveRefused::Moved(why)) => return Err(conflict("moved", why)),
        Err(MoveRefused::Rule(why)) => return Err(conflict("refused", why)),
    }
    let default_title = format!("Revert \"{}\"", original.title);
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if default_title.chars().count() <= 256 {
                default_title
            } else {
                format!("Revert #{number}")
            }
        });
    let body = match req.body.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        Some(extra) => format!("Reverts #{number}.\n\n{extra}"),
        None => format!("Reverts #{number}."),
    };
    let cr = open_request(
        &state,
        &ctx,
        &repo,
        &user,
        &title,
        &body,
        &original.base_ref,
        &branch,
        req.draft,
    )
    .await?;
    // On the original's timeline too.
    let event = Event::ChangeRequestUpdated {
        repo: repo.slug(),
        number: original.number as u64,
        head: original.head_ref.clone(),
        base: original.base_ref.clone(),
        head_sha: Some(original.head_sha.clone()),
    };
    // The revert exists now: a note that cannot be written is logged, not answered as a
    // failure (a retry would open a second one).
    if let Err(e) = state
        .store
        .note_cr_event(
            &original.id,
            "revert_opened",
            Some(&user.id),
            serde_json::json!({ "number": cr.number, "branch": branch }),
            vec![NewEvent {
                kind: event.kind().to_owned(),
                repo_id: Some(repo.id.clone()),
                payload: serde_json::to_string(&event).expect("event serialises"),
            }],
        )
        .await
    {
        tracing::warn!(error = %e, number, revert = cr.number, "noting a revert on the original failed");
    }
    state.events.notify();
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.revert",
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "number": number, "revert": cr.number, "branch": branch }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(detail(&state, &principal, &repo, cr).await?),
    ))
}
