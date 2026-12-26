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
use lorx_db::{DeliveryClaim, GithubRepoLink, NewGithubRepoLink};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use super::repos::load;
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    github_app::{self, verify_signature},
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

fn link_out(link: GithubRepoLink) -> GithubLinkOut {
    GithubLinkOut {
        full_name: format!("{}/{}", link.github_owner, link.github_name),
        owner: link.github_owner,
        name: link.github_name,
        installation_id: link.installation_id,
        enabled: link.enabled,
        created_at: link.created_at,
        updated_at: link.updated_at,
    }
}

fn valid_github_name(s: &str) -> bool {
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
    let github_login = state
        .store
        .identities_of(&user.id)
        .await?
        .into_iter()
        .find(|identity| identity.provider == "github")
        .map(|identity| identity.login);
    let Some(github_login) = github_login else {
        return Err(ApiError::field(
            "owner",
            "Link a GitHub account before linking a repository.",
        ));
    };
    match app
        .installation_for_repo(&state.http, gh_owner, gh_name)
        .await
    {
        Ok(id) if id == req.installation_id => {}
        Ok(_) => {
            return Err(ApiError::field(
                "installation_id",
                "That installation id is not the GitHub App installation for this repository.",
            ));
        }
        Err(_) => {
            return Err(ApiError::field(
                "owner",
                "This GitHub App is not installed on that repository.",
            ));
        }
    }
    let token = app
        .installation_token(&state.http, req.installation_id)
        .await
        .map_err(|_| {
            ApiError::field(
                "installation_id",
                "This GitHub App is not installed on that repository.",
            )
        })?;
    match app
        .collaborator_permission(&state.http, &token, gh_owner, gh_name, &github_login)
        .await
    {
        Ok(permission) if permission == "admin" => {}
        Ok(_) | Err(_) => {
            return Err(ApiError::field(
                "owner",
                "The linked GitHub account must be an admin of that repository.",
            ));
        }
    }
    let enabled = req.enabled.unwrap_or(true);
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
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "github_repo_taken",
                "That GitHub repository is already linked to another Lorx repository.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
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
    Ok(Json(link_out(link)))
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
    /// GitHub event name (`push`, `pull_request`, `ping`, ...).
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
