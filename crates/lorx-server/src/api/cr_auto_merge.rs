//! Arming and disarming auto-merge (HAL-1499). The merging itself is `crate::auto_merge`.

use axum::{
    Json,
    extract::{Path, State},
};
use chrono::Utc;
use lorx_core::Actor;
use lorx_db::{AutoMerge, CrState};
use serde::Deserialize;
use utoipa::ToSchema;

use super::{
    change_requests::{CrDetail, detail, find},
    repos::load,
};
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    change_requests::updated_event,
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
pub struct ArmRequest {
    /// `merge`, `squash` or `rebase`.
    pub method: String,
    /// Delete the head branch once merged.
    #[serde(default)]
    pub delete_branch: bool,
    /// For `merge` and `squash`: the commit's title (a default names the request).
    pub commit_title: Option<String>,
    /// For `merge` and `squash`: the rest of the message.
    pub commit_message: Option<String>,
}

/// Arms a change request to merge itself once everything required of it passes: open (not a
/// draft) and merging cleanly. It merges as the caller, with their access when it fires, even
/// with every client closed. Arming again replaces how it merges. If it can merge now, it does
/// before this answers.
#[utoipa::path(
    put,
    path = "/repos/{owner}/{repo}/crs/{number}/auto-merge",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = ArmRequest,
    responses(
        (status = 200, body = CrDetail),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`change_request_closed`", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn arm(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<ArmRequest>,
) -> ApiResult<Json<CrDetail>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    // It will move the base branch as the caller.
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
    if !["merge", "squash", "rebase"].contains(&req.method.as_str()) {
        return Err(ApiError::field("method", "Use merge, squash or rebase."));
    }
    let cr = find(&state, &repo, number).await?;
    if !matches!(cr.state, CrState::Open | CrState::Draft) {
        return Err(closed());
    }
    let clean = |s: Option<String>| s.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    // Not while a merge with the arming as it was is running: it finishes first. The request
    // is read again once that is over: it may have merged, or moved on, while this waited.
    let held = crate::auto_merge::lock(&cr.id).await;
    let cr = find(&state, &repo, number).await?;
    let armed = state
        .store
        .arm_auto_merge(
            &cr.id,
            &AutoMerge {
                method: req.method.clone(),
                delete_branch: req.delete_branch,
                commit_title: clean(req.commit_title),
                commit_message: clean(req.commit_message),
                by_id: user.id.clone(),
                at: Utc::now(),
            },
            vec![updated_event(&repo, &cr)],
        )
        .await?;
    drop(held);
    if !armed {
        return Err(closed());
    }
    // A new arming starts its retries afresh.
    crate::auto_merge::retries_done(&repo.id, number);
    state.events.notify();
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.auto_merge_enable",
        Some(&repo.owner_id),
        serde_json::json!({ "repo": repo.id, "number": number, "method": req.method }),
    )
    .await;
    // Whether it merges cleanly is known for the head and base as they are now, or worked out
    // in the background, and auto-merge looks again when it is.
    let now = find(&state, &repo, number).await?;
    if now.mergeability.state == "unknown" {
        crate::change_requests::schedule_mergeability(&state, &repo, number);
    } else {
        crate::auto_merge::consider(&state, &repo, number).await;
    }
    let cr = find(&state, &repo, number).await?;
    Ok(Json(detail(&state, &principal, &repo, cr).await?))
}

/// Disarms auto-merge. Anyone who could arm it can. A merge it started already finishes.
#[utoipa::path(
    delete,
    path = "/repos/{owner}/{repo}/crs/{number}/auto-merge",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses(
        (status = 200, body = CrDetail),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
pub async fn disarm(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<CrDetail>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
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
    let cr = find(&state, &repo, number).await?;
    // A merge already under way finishes first; this then finds it merged, and nothing to
    // disarm.
    let held = crate::auto_merge::lock(&cr.id).await;
    let disarmed = state
        .store
        .disarm_auto_merge(
            &cr.id,
            None,
            Some(&user.id),
            "cancelled",
            vec![updated_event(&repo, &cr)],
        )
        .await?;
    // Held only for the write: what follows needs no protection from a merge.
    drop(held);
    if disarmed {
        crate::auto_merge::retries_done(&repo.id, number);
        state.events.notify();
        audit::record_after(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "change_request.auto_merge_disable",
            Some(&repo.owner_id),
            serde_json::json!({ "repo": repo.id, "number": number }),
        )
        .await;
    }
    let cr = find(&state, &repo, number).await?;
    Ok(Json(detail(&state, &principal, &repo, cr).await?))
}

fn closed() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::CONFLICT,
        "change_request_closed",
        "Only an open change request can merge itself.",
    )
}
