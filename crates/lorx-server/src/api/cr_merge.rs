//! Merging change requests (HAL-1437), on the server, three ways:
//! - `merge`: a merge commit of the base and the head (always a new commit, as `--no-ff`);
//! - `squash`: one commit of the change on top of the base, authored by the request's author;
//! - `rebase`: the head's commits replayed onto the base, each keeping its author.
//!
//! Each makes the tree `git merge --no-ff`, `git merge --squash` or `git rebase` would, from
//! git itself with no working tree. A request that conflicts, is a draft, or whose head moved
//! since the caller looked cannot merge. The base moves as the merger's push would: the branch
//! rules apply (one that changes only through change requests accepts this), the push is
//! recorded, and its push event goes out. The request is then merged, and its head branch
//! deleted if asked.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use lorx_core::{Actor, Event, Repo};
use lorx_db::NewEvent;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{code::with_repo, repos::load};
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    hooks::MoveRefused,
    state::AppState,
};

#[derive(Deserialize, ToSchema, Clone)]
pub struct MergeRequest {
    /// `merge`, `squash` or `rebase`
    pub method: String,
    /// The head the caller saw: refused if it has moved since.
    pub head_sha: Option<String>,
    /// For `merge` and `squash`: the commit's title (a default names the request).
    pub commit_title: Option<String>,
    /// For `merge` and `squash`: the rest of the message.
    pub commit_message: Option<String>,
    /// Delete the head branch after merging.
    #[serde(default)]
    pub delete_branch: bool,
}

#[derive(Serialize, ToSchema)]
pub struct Merged {
    /// The base's new tip.
    pub merge_sha: String,
    pub method: String,
    pub branch_deleted: bool,
}

fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

/// Merges a change request into its base.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/merge",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = MergeRequest,
    responses(
        (status = 200, body = Merged),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`conflicts` (with the files), `draft`, `change_request_closed`, `moved`, `nothing_to_merge`, `unrelated`, `rebase_conflicts`, `rebase_merge_commits`, `refused` (a branch rule), `branch_missing`, `checks` (the base's rules want CI to pass or the review to find nothing at a severity; the message names each reason)", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn merge(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<MergeRequest>,
) -> ApiResult<Json<Merged>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    perform(&state, &ctx, &principal, &repo, number, req, false)
        .await
        .map(Json)
}

/// Merges request `number` as `principal`: for the endpoint, and for an armed auto-merge
/// (`auto`) firing as the one who armed it.
pub(crate) async fn perform(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    repo: &Repo,
    number: i64,
    req: MergeRequest,
    auto: bool,
) -> ApiResult<Merged> {
    permit(
        principal,
        Action::Write(Area::ChangeRequests),
        &Resource::Repo(repo),
    )
    .map_err(|d| d.into_error("this repository's change requests"))?;
    // It moves the base branch: that needs write access to the code.
    permit(principal, Action::Write(Area::Code), &Resource::Repo(repo))
        .map_err(|d| d.into_error("this repository's code"))?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    if !["merge", "squash", "rebase"].contains(&req.method.as_str()) {
        return Err(ApiError::field("method", "Use merge, squash or rebase."));
    }
    let cr = state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))?;
    match cr.state {
        lorx_db::CrState::Open => {}
        lorx_db::CrState::Draft => {
            return Err(conflict(
                "draft",
                "This change request is a draft. Mark it ready for review first.",
            ));
        }
        _ => {
            return Err(conflict(
                "change_request_closed",
                "Only an open change request can be merged.",
            ));
        }
    }
    // The branches as they are now.
    let (hr, br) = (cr.head_ref.clone(), cr.base_ref.clone());
    let (head, base) = with_repo(state, repo, move |r| {
        Ok((
            crate::code::branch_tip(r, &hr)?,
            crate::code::branch_tip(r, &br)?,
        ))
    })
    .await?;
    let (Some(head), Some(base)) = (head, base) else {
        return Err(conflict(
            "branch_missing",
            "The head or base branch is gone: restore it to merge.",
        ));
    };
    let (head, base) = (head.to_string(), base.to_string());
    if req.head_sha.as_deref().is_some_and(|h| h != head) {
        return Err(conflict(
            "moved",
            "The head moved since you looked. Review the new state and merge again.",
        ));
    }
    let dir = state.data.repo(&repo.id);
    if git::is_ancestor(&dir, &head, &base)
        .await
        .map_err(ApiError::internal)?
    {
        return Err(conflict(
            "nothing_to_merge",
            format!("{} is already in {}.", cr.head_ref, cr.base_ref),
        ));
    }
    // Worked out from the tips just read: the stored one can lag a push.
    let Some(merge_base) = git::merge_base(&dir, &base, &head)
        .await
        .map_err(ApiError::internal)?
    else {
        return Err(conflict("unrelated", "The head and base share no history."));
    };
    let merged = git::merge_tree(&dir, &base, &head, None)
        .await
        .map_err(ApiError::internal)?;
    if !merged.conflicts.is_empty() {
        let files: Vec<String> = merged.conflicts.iter().map(|c| c.path.clone()).collect();
        return Err(conflict(
            "conflicts",
            format!(
                "It conflicts with {} in: {}. Resolve the conflicts first.",
                cr.base_ref,
                files.join(", ")
            ),
        )
        .with_field("files", &files.join("\n")));
    }
    // The merge gate (HAL-1504): CI on the head and the review of the change, as the base's
    // rules ask, judged on the tips just read.
    let blockers =
        crate::merge_gate::blockers(state, repo, &cr.base_ref, &head, Some(&merge_base)).await?;
    if !blockers.is_empty() {
        return Err(conflict("checks", crate::merge_gate::refusal(&blockers)));
    }
    let email = crate::repos::noreply_email(state, &user.username);
    let merger = git::Ident {
        name: &user.username,
        email: &email,
    };
    let title = req
        .commit_title
        .clone()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());
    let extra = req.commit_message.clone().unwrap_or_default();
    let new = match req.method.as_str() {
        "merge" => {
            let title = title.unwrap_or_else(|| {
                format!("Merge change request #{} from {}", cr.number, cr.head_ref)
            });
            let body = if extra.trim().is_empty() {
                cr.title.clone()
            } else {
                extra
            };
            git::commit_tree(
                &dir,
                &merged.tree,
                &[&base, &head],
                &format!("{title}\n\n{body}\n"),
                &merger,
            )
            .await
            .map_err(ApiError::internal)?
        }
        "squash" => {
            let title = title.unwrap_or_else(|| format!("{} (#{})", cr.title, cr.number));
            let body = if extra.trim().is_empty() {
                cr.body.clone()
            } else {
                extra
            };
            // The change's author authors it; the one merging commits it.
            let author = match cr.author_id.as_deref() {
                Some(id) => state.store.user_by_id(id).await?,
                None => None,
            };
            let author_email = author
                .as_ref()
                .map(|a| crate::repos::noreply_email(state, &a.username));
            let author_ident = match (&author, &author_email) {
                (Some(a), Some(e)) => git::Ident {
                    name: &a.username,
                    email: e,
                },
                _ => git::Ident {
                    name: &user.username,
                    email: &email,
                },
            };
            let message = if body.trim().is_empty() {
                format!("{title}\n")
            } else {
                format!("{title}\n\n{}\n", body.trim_end())
            };
            git::commit_tree_as(
                &dir,
                &merged.tree,
                &[&base],
                &message,
                &author_ident,
                &merger,
            )
            .await
            .map_err(ApiError::internal)?
        }
        _ => {
            // git replays commits, not merges: a head with one (a conflict resolved on the
            // server makes one) merges or squashes instead.
            if git::has_merge_commits(&dir, &merge_base, &head)
                .await
                .map_err(ApiError::internal)?
            {
                return Err(conflict(
                    "rebase_merge_commits",
                    "It contains merge commits, which cannot be rebased. Merge or squash instead.",
                ));
            }
            match git::replay(&dir, &base, &merge_base, &head, &merger)
                .await
                .map_err(ApiError::internal)?
            {
                Some(tip) => tip,
                None => {
                    return Err(conflict(
                        "rebase_conflicts",
                        "Its commits do not replay cleanly one by one onto the base. Merge or squash instead, or rebase locally.",
                    ));
                }
            }
        }
    };
    match crate::hooks::server_move_branch(
        state,
        repo,
        principal,
        &cr.base_ref,
        &base,
        &new,
        // Merging a change request into its base: a base that changes only through change
        // requests accepts it.
        true,
    )
    .await?
    {
        Ok(()) => {}
        Err(MoveRefused::Moved(why)) => return Err(conflict("moved", why)),
        Err(MoveRefused::Rule(why)) => return Err(conflict("refused", why)),
    }
    let event = Event::ChangeRequestUpdated {
        repo: repo.slug(),
        number: cr.number as u64,
        head: cr.head_ref.clone(),
        base: cr.base_ref.clone(),
        head_sha: Some(cr.head_sha.clone()),
    };
    // The base holds it now: the request is merged, even if it was closed meanwhile. Only a
    // request already recorded as merged (the push's own sync can get there first when the
    // head lands in the base as is) stays as it was.
    if state
        .store
        .record_server_merge(
            &cr.id,
            (&base, &new),
            &new,
            Some(&user.id),
            vec![NewEvent {
                kind: event.kind().to_owned(),
                repo_id: Some(repo.id.clone()),
                payload: serde_json::to_string(&event).expect("event serialises"),
            }],
        )
        .await?
    {
        state.events.notify();
    }
    let mut branch_deleted = false;
    if req.delete_branch && cr.head_ref != repo.default_branch {
        let zero = "0".repeat(head.len());
        match crate::hooks::server_move_branch(
            state,
            repo,
            principal,
            &cr.head_ref,
            &head,
            &zero,
            false,
        )
        .await?
        {
            Ok(()) => branch_deleted = true,
            Err(why) => {
                tracing::info!(reason = ?why, "the head branch was merged but not deleted");
            }
        }
    }
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.merge",
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "number": cr.number, "method": req.method, "sha": new, "branch_deleted": branch_deleted, "auto": auto }),
    )
    .await;
    Ok(Merged {
        merge_sha: new,
        method: req.method,
        branch_deleted,
    })
}
