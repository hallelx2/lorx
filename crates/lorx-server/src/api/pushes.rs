//! Branch rules, and the history of what pushes did to a repository's refs (HAL-1491).
//!
//! Rules are enforced by the pre-receive hook (see [`crate::hooks`]); these endpoints set them.
//! Anyone who can read a repository's code can read its rules, so a refused push is never a
//! surprise; changing them is an admin action that needs step-up, and is audited.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, BranchRule, Repo, ReviewLevel};
use lorx_db::{BranchRuleFlags, RefUpdate};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use crate::{
    audit,
    auth::{context::RequestContext, step_up},
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    hooks::HISTORY_PREFIX,
    state::AppState,
};

use super::repos::load;

#[derive(Serialize, ToSchema)]
pub struct BranchRuleOut {
    pub id: String,
    /// A branch name, or a glob: `*` within one path segment, `**` across segments.
    pub pattern: String,
    /// Refuse pushes that are not fast-forwards.
    pub block_force_push: bool,
    /// Refuse deleting the branch. Implied by `block_force_push` and
    /// `require_change_request`: a protected branch deleted and pushed again could otherwise
    /// carry any history.
    pub block_deletion: bool,
    /// Refuse direct pushes that update the branch (creating it is allowed).
    pub require_change_request: bool,
    /// A change request into the branch merges only once every CI run on its head has passed.
    pub require_checks: bool,
    /// `critical`, `high`, `medium`, `low` or `info`: a change request into the branch can't
    /// merge while its review finds something at least this severe. Null: the review doesn't
    /// block.
    pub review_block_at: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<BranchRule> for BranchRuleOut {
    fn from(r: BranchRule) -> Self {
        Self {
            id: r.id,
            pattern: r.pattern,
            block_force_push: r.block_force_push,
            block_deletion: r.block_deletion,
            require_change_request: r.require_change_request,
            require_checks: r.require_checks,
            review_block_at: r.review_block_at.map(|l| l.as_str().to_owned()),
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct BranchRuleList {
    pub items: Vec<BranchRuleOut>,
}

#[derive(Deserialize, ToSchema)]
pub struct BranchRuleRequest {
    pub pattern: String,
    #[serde(default)]
    pub block_force_push: bool,
    #[serde(default)]
    pub block_deletion: bool,
    #[serde(default)]
    pub require_change_request: bool,
    #[serde(default)]
    pub require_checks: bool,
    /// `critical` … `info`, or `off` (or left out): see [`BranchRuleOut::review_block_at`].
    pub review_block_at: Option<String>,
}

/// Only the fields given change.
#[derive(Deserialize, ToSchema)]
pub struct BranchRuleUpdate {
    pub block_force_push: Option<bool>,
    pub block_deletion: Option<bool>,
    pub require_change_request: Option<bool>,
    pub require_checks: Option<bool>,
    /// `critical` … `info`, or `off` to stop the review blocking.
    pub review_block_at: Option<String>,
}

/// A request's `review_block_at`: `None` left as it was, `Some(None)` off, `Some(level)` on.
fn block_at(v: Option<&str>) -> ApiResult<Option<Option<ReviewLevel>>> {
    match v {
        None => Ok(None),
        Some("off") => Ok(Some(None)),
        Some(s) => ReviewLevel::parse(s).map(|l| Some(Some(l))).ok_or_else(|| {
            ApiError::field(
                "review_block_at",
                "Use critical, high, medium, low, info or off.",
            )
        }),
    }
}

/// Why a pattern is unusable, or None. Patterns name branches, so they follow git's branch
/// rules, with `*` allowed.
fn pattern_problem(p: &str) -> Option<&'static str> {
    let ok = !p.is_empty()
        && p.len() <= 255
        && p.bytes().all(|b| b.is_ascii_graphic())
        && !p.starts_with('/')
        && !p.ends_with('/')
        && !p.starts_with("refs/")
        && !p.contains("//")
        && !p.contains("..")
        && !p
            .split('/')
            .any(|seg| seg.starts_with('.') || seg.ends_with(".lock"))
        && !p
            .bytes()
            .any(|b| matches!(b, b'~' | b'^' | b':' | b'?' | b'[' | b'\\'))
        && !p.contains("@{");
    (!ok).then_some(
        "Use a branch name or a glob such as release/* or hotfix/** (no spaces, '..', '~', '^', ':', '?', '[' or '\\\\', and not starting with refs/).",
    )
}

async fn load_rules_repo(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
    admin: bool,
) -> ApiResult<Repo> {
    let repo = load(state, principal, owner, name, Action::Read(Area::Code)).await?;
    if admin {
        permit(principal, Action::Admin, &Resource::Repo(&repo))
            .map_err(|d| d.into_error("this repository"))?;
    }
    Ok(repo)
}

async fn audit_rule(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    repo: &Repo,
    action: &'static str,
    detail: serde_json::Value,
) {
    let me = principal.user().expect("permitted callers are signed in");
    let mut detail = detail;
    detail["repo"] = json!(repo.id);
    detail["full_name"] = json!(format!("{}/{}", repo.owner_username, repo.name));
    audit::record_after(
        state,
        ctx,
        Actor::User { id: me.id.clone() },
        action,
        Some(&repo.owner_id),
        detail,
    )
    .await;
}

/// A repository's branch rules.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/rules",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = BranchRuleList), (status = 404, body = ErrorBody))
)]
pub async fn list_rules(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<BranchRuleList>> {
    let repo = load_rules_repo(&state, &principal, &owner, &name, false).await?;
    let items = state.store.branch_rules(&repo.id).await?;
    Ok(Json(BranchRuleList {
        items: items.into_iter().map(Into::into).collect(),
    }))
}

/// Adds a branch rule. Needs admin and step-up.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/rules",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = BranchRuleRequest,
    responses(
        (status = 201, body = BranchRuleOut),
        (status = 422, description = "`validation_failed` (pattern)", body = ErrorBody),
        (status = 403, description = "`step_up_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "A rule for this pattern exists", body = ErrorBody),
    )
)]
pub async fn create_rule(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    Json(body): Json<BranchRuleRequest>,
) -> ApiResult<(StatusCode, Json<BranchRuleOut>)> {
    let repo = load_rules_repo(&state, &principal, &owner, &name, true).await?;
    if let Some(why) = pattern_problem(&body.pattern) {
        return Err(ApiError::field("pattern", why));
    }
    let review_block_at = block_at(body.review_block_at.as_deref())?.flatten();
    step_up::require(&state, &principal, &headers).await?;
    let flags = BranchRuleFlags {
        block_force_push: body.block_force_push,
        block_deletion: body.block_deletion,
        require_change_request: body.require_change_request,
        require_checks: body.require_checks,
        review_block_at,
    };
    let rule = match state
        .store
        .create_branch_rule(&repo.id, &body.pattern, flags)
        .await
    {
        Ok(r) => r,
        Err(lorx_db::Error::BranchRuleExists) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "This repository already has a rule for that pattern. Change that one instead.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    audit_rule(
        &state,
        &ctx,
        &principal,
        &repo,
        "repo.branch_rule.create",
        json!({ "rule": rule.id, "pattern": rule.pattern, "block_force_push": rule.block_force_push,
                "block_deletion": rule.block_deletion, "require_change_request": rule.require_change_request,
                "require_checks": rule.require_checks, "review_block_at": rule.review_block_at.map(ReviewLevel::as_str) }),
    )
    .await;
    Ok((StatusCode::CREATED, Json(rule.into())))
}

async fn rule_of(state: &AppState, repo: &Repo, id: &str) -> ApiResult<BranchRule> {
    state
        .store
        .branch_rules(&repo.id)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::not_found("No such branch rule."))
}

/// Changes a branch rule. Needs admin and step-up.
#[utoipa::path(
    patch,
    path = "/repos/{owner}/{repo}/rules/{id}",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path), ("id" = String, Path)),
    request_body = BranchRuleUpdate,
    responses(
        (status = 200, body = BranchRuleOut),
        (status = 403, description = "`step_up_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
pub async fn update_rule(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name, id)): Path<(String, String, String)>,
    Json(body): Json<BranchRuleUpdate>,
) -> ApiResult<Json<BranchRuleOut>> {
    let repo = load_rules_repo(&state, &principal, &owner, &name, true).await?;
    let existing = rule_of(&state, &repo, &id).await?;
    let review_block_at = block_at(body.review_block_at.as_deref())?;
    step_up::require(&state, &principal, &headers).await?;
    let flags = BranchRuleFlags {
        block_force_push: body.block_force_push.unwrap_or(existing.block_force_push),
        block_deletion: body.block_deletion.unwrap_or(existing.block_deletion),
        require_change_request: body
            .require_change_request
            .unwrap_or(existing.require_change_request),
        require_checks: body.require_checks.unwrap_or(existing.require_checks),
        review_block_at: review_block_at.unwrap_or(existing.review_block_at),
    };
    // By id: a rule deleted in the meantime is not brought back.
    let rule = state
        .store
        .update_branch_rule(&repo.id, &existing.id, flags)
        .await?
        .ok_or_else(|| ApiError::not_found("No such branch rule."))?;
    audit_rule(
        &state,
        &ctx,
        &principal,
        &repo,
        "repo.branch_rule.update",
        json!({ "rule": rule.id, "pattern": rule.pattern,
                "before": { "block_force_push": existing.block_force_push, "block_deletion": existing.block_deletion,
                            "require_change_request": existing.require_change_request,
                            "require_checks": existing.require_checks,
                            "review_block_at": existing.review_block_at.map(ReviewLevel::as_str) },
                "after": { "block_force_push": rule.block_force_push, "block_deletion": rule.block_deletion,
                           "require_change_request": rule.require_change_request,
                           "require_checks": rule.require_checks,
                           "review_block_at": rule.review_block_at.map(ReviewLevel::as_str) } }),
    )
    .await;
    Ok(Json(rule.into()))
}

/// Removes a branch rule. Needs admin and step-up.
#[utoipa::path(
    delete,
    path = "/repos/{owner}/{repo}/rules/{id}",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path), ("id" = String, Path)),
    responses(
        (status = 204),
        (status = 403, description = "`step_up_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
pub async fn delete_rule(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name, id)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let repo = load_rules_repo(&state, &principal, &owner, &name, true).await?;
    let existing = rule_of(&state, &repo, &id).await?;
    step_up::require(&state, &principal, &headers).await?;
    if !state
        .store
        .delete_branch_rule(&repo.id, &existing.pattern)
        .await?
    {
        return Err(ApiError::not_found("No such branch rule."));
    }
    audit_rule(
        &state,
        &ctx,
        &principal,
        &repo,
        "repo.branch_rule.delete",
        json!({ "rule": existing.id, "pattern": existing.pattern }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct RefUpdateOut {
    pub id: String,
    /// Every update of one push shares this.
    pub push_id: String,
    /// The full ref name, e.g. `refs/heads/main`.
    #[serde(rename = "ref")]
    pub ref_name: String,
    /// All zeros when the push created the ref.
    pub before: String,
    /// All zeros when the push deleted the ref.
    pub after: String,
    /// Not a fast-forward (or a moved tag).
    pub forced: bool,
    /// `pending`, `applied` or `failed`.
    pub status: String,
    /// The pusher's username, if the account still exists.
    pub pusher: Option<String>,
    /// Where the old head is kept, when a force-push or deletion left it behind:
    /// `refs/lorx/history/<id>`.
    pub history_ref: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct RefUpdateList {
    pub items: Vec<RefUpdateOut>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, IntoParams)]
pub struct RefUpdatePage {
    /// Only this ref: a full name (`refs/heads/main`) or a branch name (`main`).
    pub name: Option<String>,
    /// The `next_cursor` of the previous page.
    pub cursor: Option<String>,
    /// Up to 100; 30 by default.
    pub limit: Option<u64>,
}

/// What pushes did to this repository's refs, newest first: every ref, or one (`?name=`).
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/refs/history",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path), RefUpdatePage),
    responses((status = 200, body = RefUpdateList), (status = 404, body = ErrorBody))
)]
pub async fn ref_history(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(page): Query<RefUpdatePage>,
) -> ApiResult<Json<RefUpdateList>> {
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Code)).await?;
    let limit = page.limit.unwrap_or(30).clamp(1, 100);
    let name = page.name.as_deref().map(|n| {
        if n.starts_with("refs/") {
            n.to_owned()
        } else {
            format!("refs/heads/{n}")
        }
    });
    let rows: Vec<RefUpdate> = state
        .store
        .ref_updates_of_repo(&repo.id, name.as_deref(), page.cursor.as_deref(), limit + 1)
        .await?;
    let more = rows.len() as u64 > limit;
    let rows: Vec<RefUpdate> = rows.into_iter().take(limit as usize).collect();
    let next_cursor = if more {
        rows.last().map(|r| r.id.clone())
    } else {
        None
    };
    let mut names = std::collections::HashMap::<String, Option<String>>::new();
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let pusher = match &r.pusher_id {
            Some(id) => {
                if !names.contains_key(id) {
                    let n = state.store.user_by_id(id).await?.map(|u| u.username);
                    names.insert(id.clone(), n);
                }
                names.get(id).cloned().flatten()
            }
            None => None,
        };
        items.push(RefUpdateOut {
            history_ref: r.history_kept.then(|| format!("{HISTORY_PREFIX}{}", r.id)),
            id: r.id,
            push_id: r.push_id,
            ref_name: r.ref_name,
            before: r.before,
            after: r.after,
            forced: r.forced,
            status: r.status.as_str().to_owned(),
            pusher,
            created_at: r.created_at,
        });
    }
    Ok(Json(RefUpdateList { items, next_cursor }))
}

#[cfg(test)]
mod tests {
    use super::pattern_problem;

    #[test]
    fn patterns() {
        for ok in ["main", "release/*", "hotfix/**", "feat-*", "a/b/c"] {
            assert!(pattern_problem(ok).is_none(), "{ok}");
        }
        for bad in [
            "",
            "refs/heads/main",
            "/main",
            "main/",
            "a//b",
            "a..b",
            "a b",
            "a~1",
            "x.lock",
            ".hidden",
            "a?",
            "a[b]",
            "a@{1}",
        ] {
            assert!(pattern_problem(bad).is_some(), "{bad}");
        }
    }
}
