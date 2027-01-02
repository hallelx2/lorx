//! GitHub App CI bridge over the API: link a Lorx repository to a GitHub repository, and
//! receive the App's webhooks.
//!
//! Linking, inspecting and unlinking need the repository's admin (its owner). The webhook
//! is authenticated by `X-Hub-Signature-256`, not by a Lorx session.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::Actor;
use lorx_db::{DeliveryClaim, GithubRepoLink, Identity, NewGithubRepoLink};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use super::repos::load;
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    github_app::{self, GithubApp, verify_signature},
    state::AppState,
};

fn app_configured(state: &AppState) -> ApiResult<()> {
    if state.github_app.is_some() {
        Ok(())
    } else {
        Err(ApiError::not_found(
            "GitHub App CI is not set up on this server.",
        ))
    }
}

/// The GitHub account linked to a Lorx account.
pub(crate) async fn github_identity(
    state: &AppState,
    user_id: &str,
) -> ApiResult<Option<Identity>> {
    Ok(state
        .store
        .identities_of(user_id)
        .await?
        .into_iter()
        .find(|i| i.provider == "github"))
}

pub(crate) fn github_unreachable(e: anyhow::Error) -> ApiError {
    tracing::warn!(error = %e, "asking GitHub failed");
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        "github_unreachable",
        "GitHub did not answer. Try again in a moment.",
    )
}

/// Refuses unless this installation covers `owner/name` and the person administers it there.
pub(crate) async fn prove_admin(
    state: &AppState,
    app: &GithubApp,
    identity: &Identity,
    installation_id: i64,
    owner: &str,
    name: &str,
) -> ApiResult<()> {
    match app
        .installation_for_repo(&state.http, owner, name)
        .await
        .map_err(github_unreachable)?
    {
        Some(id) if id == installation_id => {}
        Some(_) => {
            return Err(ApiError::field(
                "installation_id",
                "That installation id is not the GitHub App installation for this repository.",
            ));
        }
        None => {
            return Err(ApiError::field(
                "owner",
                "This GitHub App is not installed on that repository.",
            ));
        }
    }
    if app
        .is_admin(&state.http, installation_id, owner, name, identity)
        .await
        .map_err(github_unreachable)?
    {
        return Ok(());
    }
    Err(ApiError::field(
        "owner",
        "The linked GitHub account must be an admin of that repository. If you renamed your GitHub account, sign in with GitHub again first.",
    ))
}

pub(crate) fn link_out(link: GithubRepoLink) -> GithubLinkOut {
    GithubLinkOut {
        full_name: format!("{}/{}", link.github_owner, link.github_name),
        owner: link.github_owner,
        name: link.github_name,
        installation_id: link.installation_id,
        enabled: link.enabled,
        created_at: link.created_at,
        updated_at: link.updated_at,
        access_lost_at: link.access_lost_at,
    }
}

pub(crate) fn valid_github_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[derive(Serialize, ToSchema)]
pub struct GithubLinkOut {
    pub owner: String,
    pub name: String,
    /// `owner/name` on GitHub.
    pub full_name: String,
    pub installation_id: i64,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Since when the GitHub App cannot reach the repository: it was removed or suspended
    /// there. Pushes and pull requests start no runs until access returns.
    pub access_lost_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, ToSchema)]
pub struct GithubLinkRequest {
    /// GitHub owner (user or organisation).
    pub owner: String,
    /// GitHub repository name.
    pub name: String,
    /// The GitHub App installation that can read this repository.
    pub installation_id: i64,
    /// When false, webhooks for this repository are ignored. Default true.
    pub enabled: Option<bool>,
}

/// The GitHub repository linked to this Lorx repository, if any.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/github",
    tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses(
        (status = 200, body = GithubLinkOut),
        (status = 404, body = ErrorBody)
    )
)]
pub async fn get_link(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<GithubLinkOut>> {
    app_configured(&state)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    let link = state
        .store
        .github_link_by_repo(&repo.id)
        .await?
        .ok_or_else(|| ApiError::not_found("This repository is not linked to GitHub."))?;
    Ok(Json(link_out(link)))
}

/// Links this Lorx repository to a GitHub repository, or replaces the existing link.
#[utoipa::path(
    put,
    path = "/repos/{owner}/{repo}/github",
    tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = GithubLinkRequest,
    responses(
        (status = 200, body = GithubLinkOut),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`github_repo_taken`", body = ErrorBody),
        (status = 422, body = ErrorBody)
    )
)]
pub async fn put_link(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<GithubLinkRequest>,
) -> ApiResult<Json<GithubLinkOut>> {
    app_configured(&state)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    let gh_owner = req.owner.trim();
    let gh_name = req.name.trim().trim_end_matches(".git");
    if !valid_github_name(gh_owner) {
        return Err(ApiError::field("owner", "Use the GitHub owner name."));
    }
    if !valid_github_name(gh_name) {
        return Err(ApiError::field("name", "Use the GitHub repository name."));
    }
    if req.installation_id <= 0 {
        return Err(ApiError::field(
            "installation_id",
            "Use the GitHub App installation id.",
        ));
    }
    let Some(app) = state.github_app.as_ref() else {
        return Err(ApiError::not_found(
            "GitHub App CI is not set up on this server.",
        ));
    };
    let Some(user) = principal.user() else {
        return Err(ApiError::field(
            "owner",
            "Link a GitHub account before linking a repository.",
        ));
    };
    let Some(identity) = github_identity(&state, &user.id).await? else {
        return Err(ApiError::field(
            "owner",
            "Link a GitHub account before linking a repository.",
        ));
    };
    let seen = state.visibility_epoch(&repo.id);
    if let Err(e) = prove_admin(
        &state,
        app,
        &identity,
        req.installation_id,
        gh_owner,
        gh_name,
    )
    .await
    {
        // Hide only when this request is about the repository already linked, and no newer
        // copy has confirmed that link since this request started.
        match state.store.github_link_by_repo(&repo.id).await {
            Ok(Some(link))
                if link.github_owner.eq_ignore_ascii_case(gh_owner)
                    && link.github_name.eq_ignore_ascii_case(gh_name) =>
            {
                github_app::hide_if_current(&state, &repo.id, gh_owner, gh_name, seen)
                    .await
                    .map_err(ApiError::internal)?;
            }
            Ok(_) => {}
            Err(read) => {
                github_app::hide_if_current(&state, &repo.id, gh_owner, gh_name, seen)
                    .await
                    .map_err(ApiError::internal)?;
                return Err(read.into());
            }
        }
        return Err(e);
    }
    let enabled = req.enabled.unwrap_or(true);
    // Stay private, and replace the link, under the same lock as visibility copies.
    let lock = state.visibility_lock(&repo.id).await;
    let guard = lock.lock().await;
    state
        .store
        .set_repo_visibility(&repo.id, lorx_core::Visibility::Private)
        .await?;
    let link = match state
        .store
        .put_github_link(NewGithubRepoLink {
            repo_id: &repo.id,
            github_owner: gh_owner,
            github_name: gh_name,
            installation_id: req.installation_id,
            enabled,
        })
        .await
    {
        Ok(link) => link,
        Err(lorx_db::Error::GithubRepoTaken) => {
            drop(guard);
            restore_link_visibility(&state, app, &repo.id).await;
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "github_repo_taken",
                "That GitHub repository is already linked to another Lorx repository.",
            ));
        }
        Err(lorx_db::Error::RepoGone) => {
            return Err(ApiError::not_found("Repository not found."));
        }
        Err(e) => return Err(e.into()),
    };
    drop(guard);
    if let Some(user) = principal.user() {
        audit::record_after(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "github.link",
            Some(&repo.id),
            json!({
                "repo": repo.id,
                "github": format!("{gh_owner}/{gh_name}"),
                "installation_id": req.installation_id,
                "enabled": enabled,
            }),
        )
        .await;
    }
    if let Err(e) = github_app::copy_visibility(&state, app, &link).await {
        // copy_visibility hides this link under the same lock, unless a newer copy already
        // confirmed a replacement.
        return Err(ApiError::internal(e));
    }
    Ok(Json(link_out(link)))
}

/// Puts visibility back from the link that is still stored, after a failed replacement.
async fn restore_link_visibility(state: &crate::state::AppState, app: &GithubApp, repo_id: &str) {
    let Ok(Some(link)) = state.store.github_link_by_repo(repo_id).await else {
        return;
    };
    if let Err(e) = github_app::copy_visibility(state, app, &link).await {
        // copy_visibility already hid this link if it is still current.
        tracing::warn!(error = %e, repo = %repo_id, "restoring visibility after a failed relink failed");
    }
}

/// Unlinks GitHub from this Lorx repository. Webhooks for it are ignored afterwards.
#[utoipa::path(
    delete,
    path = "/repos/{owner}/{repo}/github",
    tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub async fn delete_link(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    app_configured(&state)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    if !state.store.delete_github_link(&repo.id).await? {
        return Err(ApiError::not_found(
            "This repository is not linked to GitHub.",
        ));
    }
    if let Some(user) = principal.user() {
        audit::record_after(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "github.unlink",
            Some(&repo.id),
            json!({ "repo": repo.id }),
        )
        .await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct FailedDeliveryOut {
    pub id: String,
    pub event: String,
    pub attempts: i32,
    pub error: Option<String>,
    pub received_at: DateTime<Utc>,
}

/// Pushes and pull requests Lorx gave up on for this linked repository.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/github/deliveries",
    tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = Vec<FailedDeliveryOut>), (status = 404, body = ErrorBody))
)]
pub async fn list_failed_deliveries(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<Vec<FailedDeliveryOut>>> {
    app_configured(&state)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    let link = state
        .store
        .github_link_by_repo(&repo.id)
        .await?
        .ok_or_else(|| ApiError::not_found("This repository is not linked to GitHub."))?;
    let rows = state
        .store
        .exhausted_github_deliveries(&link.github_owner, &link.github_name)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|d| FailedDeliveryOut {
                id: d.id,
                event: d.event,
                attempts: d.attempts,
                error: d.error,
                received_at: d.received_at,
            })
            .collect(),
    ))
}

/// Tries an exhausted delivery again.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/github/deliveries/{id}/retry",
    tag = "github",
    params(("owner" = String, Path), ("repo" = String, Path), ("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub async fn retry_failed_delivery(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, id)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    app_configured(&state)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    let link = state
        .store
        .github_link_by_repo(&repo.id)
        .await?
        .ok_or_else(|| ApiError::not_found("This repository is not linked to GitHub."))?;
    let Some(delivery) = state.store.github_delivery(&id).await? else {
        return Err(ApiError::not_found("No such delivery."));
    };
    let belongs = serde_json::from_str::<serde_json::Value>(&delivery.payload)
        .ok()
        .and_then(|v| {
            let o = v.pointer("/repository/owner/login")?.as_str()?;
            let n = v.pointer("/repository/name")?.as_str()?;
            Some(
                o.eq_ignore_ascii_case(&link.github_owner)
                    && n.eq_ignore_ascii_case(&link.github_name),
            )
        })
        .unwrap_or(false);
    if !belongs
        || !link.enabled
        || link.access_lost_at.is_some()
        || !state.store.retry_github_delivery(&id).await?
    {
        return Err(ApiError::not_found("No such delivery."));
    }
    if let Some(app) = &state.github_app {
        app.notify();
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct WebhookAccepted {
    /// `accepted`, `duplicate` or `ignored`.
    pub status: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Header)]
#[allow(dead_code)]
pub struct WebhookHeaders {
    /// HMAC-SHA256 of the raw body, as `sha256=` plus lowercase hex.
    #[param(rename = "X-Hub-Signature-256")]
    pub x_hub_signature_256: String,
    /// GitHub's delivery id. A repeated id is ignored once the delivery is done.
    #[param(rename = "X-GitHub-Delivery")]
    pub x_github_delivery: String,
    /// GitHub event name (`push`, `pull_request`, `check_run`, `check_suite`, `ping`, ...).
    #[param(rename = "X-GitHub-Event")]
    pub x_github_event: Option<String>,
}

/// GitHub App webhook. Verifies `X-Hub-Signature-256` and deduplicates `X-GitHub-Delivery`.
#[utoipa::path(
    post,
    path = "/github/app/webhook",
    tag = "github",
    params(WebhookHeaders),
    request_body(content = serde_json::Value, description = "GitHub webhook payload", content_type = "application/json"),
    responses(
        (status = 202, body = WebhookAccepted),
        (status = 200, body = WebhookAccepted),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: String,
) -> ApiResult<(StatusCode, Json<WebhookAccepted>)> {
    let Some(app) = state.github_app.as_ref() else {
        return Err(ApiError::not_found(
            "GitHub App CI is not set up on this server.",
        ));
    };
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok());
    if !verify_signature(&app.webhook_secret, body.as_bytes(), signature) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "X-Hub-Signature-256 does not match.",
        ));
    }
    let delivery = headers
        .get("x-github-delivery")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .ok_or_else(|| {
            ApiError::bad_request("missing_delivery", "X-GitHub-Delivery is required.")
        })?;
    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");
    match github_app::accept_delivery(&state, delivery, event, &body).await? {
        DeliveryClaim::Duplicate => Ok((
            StatusCode::OK,
            Json(WebhookAccepted {
                status: "duplicate".into(),
            }),
        )),
        DeliveryClaim::Fresh | DeliveryClaim::Retry => Ok((
            StatusCode::ACCEPTED,
            Json(WebhookAccepted {
                status: "accepted".into(),
            }),
        )),
    }
}
