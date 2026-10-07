//! Secrets for actions (HAL-2342): set, list and delete a repository's or an account's secrets.
//!
//! - Only a repository's admins (its owner, today) manage its secrets, and only an account
//!   manages its own; always from a browser session, never with a token.
//! - Setting or deleting one needs step-up, like every risky action.
//! - A value goes in and never comes out: listing gives names and when and by whom each was set.
//! - Every change is audited, by name, never with its value.
//! - An account's secret reaches only the repositories listed for it (HAL-2364), all of them
//!   the account's own. A new one reaches none until some are given.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, Repo};
use lorx_db::{SecretMeta, SecretScope};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::repos::load;
use crate::{
    audit,
    auth::{context::RequestContext, session::CurrentUser, step_up},
    authz::{Action, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    secrets::{MAX_VALUE_BYTES, MIN_MASKED_CHARS, invalid_name},
    state::AppState,
};

/// How many secrets one account may set or delete in an hour.
const CHANGES_PER_HOUR: u32 = 120;
/// The most secrets a repository or an account holds.
const MAX_SECRETS: usize = 200;

#[derive(Serialize, ToSchema)]
pub struct SecretOut {
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Who last set it (a username), when known.
    pub updated_by: Option<String>,
    /// An account secret's reach: the repositories (`owner/name`) whose jobs may be given it.
    /// Absent for a repository's own secret.
    pub repositories: Option<Vec<String>>,
}

#[derive(Serialize, ToSchema)]
pub struct SecretsOut {
    pub items: Vec<SecretOut>,
    /// Whether this server can keep secrets (it has a key to seal them with).
    pub enabled: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct SetSecretRequest {
    /// The value. It is sealed at once and can never be read back.
    pub value: String,
    /// An account secret only: the repositories (`owner/name`, the account's own) it reaches,
    /// replacing what it reached. Left out, a new secret reaches none and a replaced one keeps
    /// its reach.
    pub repositories: Option<Vec<String>>,
}

#[derive(Deserialize, ToSchema)]
pub struct SecretReachRequest {
    /// The repositories (`owner/name`, the account's own) the secret reaches: all of them, and
    /// no others. Empty for none.
    pub repositories: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SetSecretOut {
    pub secret: SecretOut,
    /// Whether this replaced an existing secret of that name.
    pub replaced: bool,
    /// Something to know about the value, such as one too short to be hidden in logs.
    pub warning: Option<String>,
}

async fn out(state: &AppState, m: SecretMeta) -> ApiResult<SecretOut> {
    let updated_by = match &m.updated_by {
        Some(id) => state.store.user_by_id(id).await?.map(|u| u.username),
        None => None,
    };
    let repositories = match m.repositories {
        Some(ids) => {
            let mut names = Vec::new();
            for id in ids {
                if let Some(r) = state.store.repo_by_id(&id).await? {
                    names.push(format!("{}/{}", r.owner_username, r.name));
                }
            }
            names.sort();
            Some(names)
        }
        None => None,
    };
    Ok(SecretOut {
        name: m.name,
        created_at: m.created_at,
        updated_at: m.updated_at,
        updated_by,
        repositories,
    })
}

/// The ids of `slugs`, each an `owner/name` the account owns. A 422 naming the first that isn't.
async fn own_repos(state: &AppState, account_id: &str, slugs: &[String]) -> ApiResult<Vec<String>> {
    if slugs.len() > MAX_SECRETS {
        return Err(ApiError::field(
            "repositories",
            &format!("A secret reaches at most {MAX_SECRETS} repositories."),
        ));
    }
    let mut ids = Vec::new();
    for slug in slugs {
        let found = match slug.split_once('/') {
            Some((owner, name)) => state.store.repo_by_slug(owner, name).await?,
            None => None,
        };
        match found {
            Some(r) if r.owner_id == account_id && r.deleted_at.is_none() => ids.push(r.id),
            _ => {
                return Err(ApiError::field(
                    "repositories",
                    &format!("{slug} is not one of this account's repositories."),
                ));
            }
        }
    }
    Ok(ids)
}

/// Gives an account secret its reach, and audits it. The secret must exist.
async fn set_reach(
    state: &AppState,
    ctx: &RequestContext,
    account_id: &str,
    name: &str,
    slugs: &[String],
) -> ApiResult<()> {
    let ids = own_repos(state, account_id, slugs).await?;
    if !state.store.set_secret_reach(account_id, name, &ids).await? {
        return Err(ApiError::not_found("No secret of that name."));
    }
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: account_id.to_owned(),
        },
        "secret.reach",
        Some(account_id),
        json!({ "account": account_id, "name": name, "repos": ids }),
    )
    .await;
    Ok(())
}

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "secrets_unavailable",
        "This server has no key to seal secrets with (secrets.master_key_file), so it cannot keep them.",
    )
}

/// The caller's session: secrets are never managed with a token.
fn session_only(principal: &Principal) -> ApiResult<()> {
    match principal {
        Principal::Anonymous => Err(ApiError::unauthenticated()),
        p if p.session().is_none() => Err(ApiError::forbidden(
            "session_required",
            "Secrets are managed from a signed-in browser session, not with a token.",
        )),
        _ => Ok(()),
    }
}

async fn admin_repo(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
) -> ApiResult<Repo> {
    session_only(principal)?;
    load(state, principal, owner, name, Action::Admin).await
}

async fn list(state: &AppState, scope: SecretScope, owner_id: &str) -> ApiResult<SecretsOut> {
    let mut items = Vec::new();
    for m in state.store.secrets_of(scope, owner_id).await? {
        items.push(out(state, m).await?);
    }
    Ok(SecretsOut {
        items,
        enabled: state.secret_keys.is_some(),
    })
}

/// Seals and stores a secret, after the checks every set shares. The subject is whose audit log
/// the change goes to.
#[allow(clippy::too_many_arguments)]
async fn set(
    state: &AppState,
    ctx: &RequestContext,
    user_id: &str,
    scope: SecretScope,
    owner_id: &str,
    subject: &str,
    where_: serde_json::Value,
    name: &str,
    value: &str,
    repositories: Option<&[String]>,
) -> ApiResult<SetSecretOut> {
    let keys = state.secret_keys.clone().ok_or_else(unavailable)?;
    if let Some(why) = invalid_name(name) {
        return Err(ApiError::field("name", why));
    }
    if scope == SecretScope::Repo && repositories.is_some() {
        return Err(ApiError::field(
            "repositories",
            "A repository's secret is its own: only an account's secrets list repositories.",
        ));
    }
    // Checked before anything is stored, so a bad list leaves no secret behind.
    if let Some(slugs) = repositories {
        own_repos(state, owner_id, slugs).await?;
    }
    if value.is_empty() {
        return Err(ApiError::field("value", "A secret needs a value."));
    }
    if value.len() > MAX_VALUE_BYTES {
        return Err(ApiError::field(
            "value",
            &format!("A secret holds at most {} KB.", MAX_VALUE_BYTES / 1024),
        ));
    }
    state
        .limits
        .hit(
            &format!("secrets:change:{user_id}"),
            CHANGES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    let existing = state.store.secrets_of(scope, owner_id).await?;
    if existing.len() >= MAX_SECRETS && !existing.iter().any(|s| s.name == name) {
        return Err(ApiError::field(
            "name",
            &format!(
                "A repository or account holds {MAX_SECRETS} secrets. Delete one you no longer use."
            ),
        ));
    }
    let sealed = keys.seal(scope, owner_id, name, value.as_bytes());
    let created = state
        .store
        .put_secret(scope, owner_id, &sealed, user_id)
        .await?;
    let mut details = where_;
    details["name"] = json!(name);
    details["replaced"] = json!(!created);
    // Audited as soon as the value is stored, whatever happens to its reach after.
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user_id.to_owned(),
        },
        "secret.set",
        Some(subject),
        details,
    )
    .await;
    if let Some(slugs) = repositories {
        set_reach(state, ctx, owner_id, name, slugs).await?;
    }
    let meta = state
        .store
        .secrets_of(scope, owner_id)
        .await?
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("a secret just set is gone")))?;
    let secret = out(state, meta).await?;
    let mut warnings = Vec::new();
    if value.chars().count() < MIN_MASKED_CHARS {
        warnings.push(format!(
            "Values shorter than {MIN_MASKED_CHARS} characters are not hidden in logs: hiding them would hide every match."
        ));
    }
    if secret.repositories.as_ref().is_some_and(|r| r.is_empty()) {
        warnings
            .push("It reaches no repository yet: list the ones whose jobs may have it.".to_owned());
    }
    Ok(SetSecretOut {
        secret,
        replaced: !created,
        warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
    })
}

#[allow(clippy::too_many_arguments)]
async fn delete(
    state: &AppState,
    ctx: &RequestContext,
    user_id: &str,
    scope: SecretScope,
    owner_id: &str,
    subject: &str,
    where_: serde_json::Value,
    name: &str,
) -> ApiResult<StatusCode> {
    state
        .limits
        .hit(
            &format!("secrets:change:{user_id}"),
            CHANGES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    if !state.store.delete_secret(scope, owner_id, name).await? {
        return Err(ApiError::not_found("No secret of that name."));
    }
    let mut details = where_;
    details["name"] = json!(name);
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user_id.to_owned(),
        },
        "secret.delete",
        Some(subject),
        details,
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---- a repository's ------------------------------------------------------------------------

/// A repository's secrets, by name. Its admins only, from a browser session.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/secrets",
    operation_id = "repo_secrets_list",
    tag = "secrets",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses(
        (status = 200, body = SecretsOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`session_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
pub async fn repo_list(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<SecretsOut>> {
    let repo = admin_repo(&state, &principal, &owner, &name).await?;
    Ok(Json(list(&state, SecretScope::Repo, &repo.id).await?))
}

/// Sets a repository secret, replacing one of the same name. Needs step-up.
#[utoipa::path(
    put,
    path = "/repos/{owner}/{repo}/secrets/{name}",
    operation_id = "repo_secrets_set",
    tag = "secrets",
    params(("owner" = String, Path), ("repo" = String, Path), ("name" = String, Path)),
    request_body = SetSecretRequest,
    responses(
        (status = 200, body = SetSecretOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`, `session_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, description = "`secrets_unavailable`: the server has no key to seal secrets with", body = ErrorBody),
    )
)]
pub async fn repo_set(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name, secret)): Path<(String, String, String)>,
    Json(req): Json<SetSecretRequest>,
) -> ApiResult<Json<SetSecretOut>> {
    let repo = admin_repo(&state, &principal, &owner, &name).await?;
    step_up::require(&state, &principal, &headers).await?;
    let user = principal.user().ok_or_else(ApiError::unauthenticated)?;
    Ok(Json(
        set(
            &state,
            &ctx,
            &user.id,
            SecretScope::Repo,
            &repo.id,
            &repo.owner_id,
            json!({ "repo": repo.id }),
            &secret,
            &req.value,
            req.repositories.as_deref(),
        )
        .await?,
    ))
}

/// Deletes a repository secret. Needs step-up.
#[utoipa::path(
    delete,
    path = "/repos/{owner}/{repo}/secrets/{name}",
    operation_id = "repo_secrets_delete",
    tag = "secrets",
    params(("owner" = String, Path), ("repo" = String, Path), ("name" = String, Path)),
    responses(
        (status = 204),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`, `session_required`, or not an admin", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn repo_delete(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name, secret)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let repo = admin_repo(&state, &principal, &owner, &name).await?;
    step_up::require(&state, &principal, &headers).await?;
    let user = principal.user().ok_or_else(ApiError::unauthenticated)?;
    delete(
        &state,
        &ctx,
        &user.id,
        SecretScope::Repo,
        &repo.id,
        &repo.owner_id,
        json!({ "repo": repo.id }),
        &secret,
    )
    .await
}

// ---- an account's --------------------------------------------------------------------------

/// The signed-in account's secrets, by name, each with the repositories it reaches.
#[utoipa::path(
    get,
    path = "/user/secrets",
    operation_id = "account_secrets_list",
    tag = "secrets",
    responses((status = 200, body = SecretsOut), (status = 401, body = ErrorBody))
)]
pub async fn account_list(
    State(state): State<AppState>,
    current: CurrentUser,
) -> ApiResult<Json<SecretsOut>> {
    Ok(Json(
        list(&state, SecretScope::Account, &current.user.id).await?,
    ))
}

/// Sets one of the account's secrets. Needs step-up.
#[utoipa::path(
    put,
    path = "/user/secrets/{name}",
    operation_id = "account_secrets_set",
    tag = "secrets",
    params(("name" = String, Path)),
    request_body = SetSecretRequest,
    responses(
        (status = 200, body = SetSecretOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`", body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, description = "`secrets_unavailable`", body = ErrorBody),
    )
)]
pub async fn account_set(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(secret): Path<String>,
    Json(req): Json<SetSecretRequest>,
) -> ApiResult<Json<SetSecretOut>> {
    step_up::require_session(&state, &current.session, &headers).await?;
    let id = current.user.id.clone();
    Ok(Json(
        set(
            &state,
            &ctx,
            &id,
            SecretScope::Account,
            &id,
            &id,
            json!({ "account": id }),
            &secret,
            &req.value,
            req.repositories.as_deref(),
        )
        .await?,
    ))
}

/// Sets which of the account's repositories one of its secrets reaches, replacing what it
/// reached. Needs step-up.
#[utoipa::path(
    put,
    path = "/user/secrets/{name}/repositories",
    operation_id = "account_secrets_set_repositories",
    tag = "secrets",
    params(("name" = String, Path)),
    request_body = SecretReachRequest,
    responses(
        (status = 200, body = SecretOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn account_set_repositories(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(secret): Path<String>,
    Json(req): Json<SecretReachRequest>,
) -> ApiResult<Json<SecretOut>> {
    step_up::require_session(&state, &current.session, &headers).await?;
    let id = current.user.id.clone();
    state
        .limits
        .hit(
            &format!("secrets:change:{id}"),
            CHANGES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    set_reach(&state, &ctx, &id, &secret, &req.repositories).await?;
    let meta = state
        .store
        .secrets_of(SecretScope::Account, &id)
        .await?
        .into_iter()
        .find(|s| s.name == secret)
        .ok_or_else(|| ApiError::not_found("No secret of that name."))?;
    Ok(Json(out(&state, meta).await?))
}

/// Deletes one of the account's secrets. Needs step-up.
#[utoipa::path(
    delete,
    path = "/user/secrets/{name}",
    operation_id = "account_secrets_delete",
    tag = "secrets",
    params(("name" = String, Path)),
    responses(
        (status = 204),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn account_delete(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(secret): Path<String>,
) -> ApiResult<StatusCode> {
    step_up::require_session(&state, &current.session, &headers).await?;
    let id = current.user.id.clone();
    delete(
        &state,
        &ctx,
        &id,
        SecretScope::Account,
        &id,
        &id,
        json!({ "account": id }),
        &secret,
    )
    .await
}
