//! Personal access tokens (HAL-1481): list, create, renew, revoke and delete your own.
//!
//! Managing tokens is account management, so it needs a browser session: a token can neither
//! see nor mint tokens. Creating and renewing mint lasting access, so they need step-up too.
//! The secret is returned once, at creation, and never stored.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, Level, Permissions, RepoScope, Token, TokenKind};
use lorx_db::NewToken;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    audit,
    auth::{
        context::RequestContext,
        session::CurrentUser,
        step_up,
        tokens::{SecretKind, last4, new_secret, sha256_hex},
    },
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

const CREATES_PER_HOUR: u32 = 30;

/// Unicode bidirectional formatting characters, which can make text display in another order.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}
/// Renewal adds this much, up to a year after creation.
const RENEW_BY_DAYS: i64 = 30;
const MAX_LIFETIME_DAYS: i64 = 365;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    #[default]
    None,
    Read,
    Write,
}

impl From<AccessLevel> for Level {
    fn from(l: AccessLevel) -> Self {
        match l {
            AccessLevel::None => Level::None,
            AccessLevel::Read => Level::Read,
            AccessLevel::Write => Level::Write,
        }
    }
}

impl From<Level> for AccessLevel {
    fn from(l: Level) -> Self {
        match l {
            Level::None => AccessLevel::None,
            Level::Read => AccessLevel::Read,
            Level::Write => AccessLevel::Write,
        }
    }
}

/// Permission per repository area. Missing areas are `none`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, Default)]
#[serde(default)]
pub struct TokenPermissions {
    /// Clone, fetch (read); push (write).
    pub code: AccessLevel,
    pub change_requests: AccessLevel,
    pub issues: AccessLevel,
    /// Runs and their artifacts.
    pub runs: AccessLevel,
    pub releases: AccessLevel,
    /// Create repositories under your own account (`POST /repos`).
    pub create_repos: bool,
}

impl From<TokenPermissions> for Permissions {
    fn from(p: TokenPermissions) -> Self {
        Permissions {
            code: p.code.into(),
            change_requests: p.change_requests.into(),
            issues: p.issues.into(),
            runs: p.runs.into(),
            releases: p.releases.into(),
            create_repos: p.create_repos,
        }
    }
}

impl From<Permissions> for TokenPermissions {
    fn from(p: Permissions) -> Self {
        TokenPermissions {
            code: p.code.into(),
            change_requests: p.change_requests.into(),
            issues: p.issues.into(),
            runs: p.runs.into(),
            releases: p.releases.into(),
            create_repos: p.create_repos,
        }
    }
}

/// Which repositories the token reaches: `"all_mine"`, `{ "repo": "owner/name" }` or
/// `{ "org": "handle" }` (organisations arrive in Step 1c).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum RepoScopeRequest {
    Word(ScopeWord),
    Repo { repo: String },
    Org { org: String },
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScopeWord {
    /// Every repository you own.
    AllMine,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenScope {
    /// `all_mine`, `repo` or `org`
    pub kind: String,
    /// `owner/name` for a repository scope (absent if that repository has since gone).
    pub repo: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenOut {
    pub id: String,
    /// `pat`
    pub kind: String,
    pub name: String,
    /// `lorx_pat_…abcd`: enough to tell tokens apart, useless to anyone else.
    pub display: String,
    pub repo_scope: TokenScope,
    pub permissions: TokenPermissions,
    /// `active`, `expired` or `revoked`
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Renewals stop here, a year after creation.
    pub max_expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub last_used_ip: Option<String>,
    pub revoked_at: Option<DateTime<Utc>>,
}

async fn token_out(state: &AppState, t: Token) -> ApiResult<TokenOut> {
    let now = Utc::now();
    let status = if t.revoked_at.is_some() {
        "revoked"
    } else if t.expires_at <= now {
        "expired"
    } else {
        "active"
    };
    let repo_scope = match &t.repo_scope {
        RepoScope::AllMine => TokenScope {
            kind: "all_mine".into(),
            repo: None,
        },
        RepoScope::Repo(id) => TokenScope {
            kind: "repo".into(),
            repo: state
                .store
                .repo_by_id(id)
                .await?
                .map(|r| format!("{}/{}", r.owner_username, r.name)),
        },
        RepoScope::Org(_) => TokenScope {
            kind: "org".into(),
            repo: None,
        },
    };
    Ok(TokenOut {
        display: format!("{}…{}", SecretKind::Pat.prefix(), t.last4),
        kind: t.kind.as_str().to_owned(),
        status: status.to_owned(),
        permissions: t.permissions.into(),
        repo_scope,
        id: t.id,
        name: t.name,
        created_at: t.created_at,
        expires_at: t.expires_at,
        max_expires_at: t.max_expires_at,
        last_used_at: t.last_used_at,
        last_used_ip: t.last_used_ip,
        revoked_at: t.revoked_at,
    })
}

#[derive(Serialize, ToSchema)]
pub struct TokenList {
    pub items: Vec<TokenOut>,
}

/// Your tokens, newest first, with when and where each was last used.
#[utoipa::path(
    operation_id = "tokens_list",
    get,
    path = "/user/tokens",
    tag = "account",
    responses((status = 200, body = TokenList), (status = 401, body = ErrorBody), (status = 403, description = "`session_required`", body = ErrorBody))
)]
pub async fn list(
    State(state): State<AppState>,
    current: CurrentUser,
) -> ApiResult<Json<TokenList>> {
    let mut items = Vec::new();
    for t in state.store.tokens_of(&current.user.id).await? {
        items.push(token_out(&state, t).await?);
    }
    Ok(Json(TokenList { items }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewTokenRequest {
    pub name: String,
    /// 7, 30, 90 or 365.
    pub expires_in_days: i64,
    pub repo_scope: RepoScopeRequest,
    pub permissions: TokenPermissions,
}

#[derive(Serialize, ToSchema)]
pub struct CreatedToken {
    pub token: TokenOut,
    /// Shown once. Store it now: it cannot be retrieved again.
    pub secret: String,
}

/// Creates a personal access token. Needs step-up. The secret is in this response only.
#[utoipa::path(
    operation_id = "tokens_create",
    post,
    path = "/user/tokens",
    tag = "account",
    request_body = NewTokenRequest,
    responses(
        (status = 201, body = CreatedToken),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required` or `session_required`", body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Json(req): Json<NewTokenRequest>,
) -> ApiResult<(StatusCode, Json<CreatedToken>)> {
    step_up::require_session(&state, &current.session, &headers).await?;
    let user = &current.user;
    state
        .limits
        .hit(
            &format!("tokens:create:{}", user.id),
            CREATES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;

    let mut fields = BTreeMap::new();
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        fields.insert("name".into(), "Name it (up to 100 characters).".into());
    } else if name.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        // Names appear in emails and lists: no line breaks or direction overrides that could
        // make one read as something else.
        fields.insert("name".into(), "Use printable characters only.".into());
    }
    if ![7, 30, 90, 365].contains(&req.expires_in_days) {
        fields.insert(
            "expires_in_days".into(),
            "Choose 7, 30, 90 or 365 days.".into(),
        );
    }
    let permissions: Permissions = req.permissions.into();
    if permissions.is_empty() {
        fields.insert(
            "permissions".into(),
            "Grant at least one permission.".into(),
        );
    }
    let scope = match &req.repo_scope {
        RepoScopeRequest::Word(ScopeWord::AllMine) => Some(RepoScope::AllMine),
        RepoScopeRequest::Repo { repo } => {
            // Only a repository you administer; anything you cannot see gets the same answer as
            // a repository that does not exist.
            let found = match repo.split_once('/') {
                Some((owner, name)) => state.store.repo_by_slug(owner, name).await?,
                None => None,
            };
            let principal = Principal::Session {
                user: user.clone(),
                session: current.session.clone(),
            };
            match found {
                Some(r)
                    if r.deleted_at.is_none()
                        && permit(&principal, Action::Admin, &Resource::Repo(&r)).is_ok() =>
                {
                    Some(RepoScope::Repo(r.id))
                }
                Some(r)
                    if r.deleted_at.is_none()
                        && permit(&principal, Action::Read(Area::Code), &Resource::Repo(&r))
                            .is_ok() =>
                {
                    fields.insert(
                        "repo_scope".into(),
                        "You can only scope a token to your own repositories.".into(),
                    );
                    None
                }
                _ => {
                    fields.insert("repo_scope".into(), "No such repository.".into());
                    None
                }
            }
        }
        RepoScopeRequest::Org { org } => {
            // No organisation exists before Step 1c, so no handle can name one.
            fields.insert(
                "repo_scope".into(),
                format!("No organisation named {org:?}."),
            );
            None
        }
    };
    // A token held to one repository can never create one (authz requires `AllMine`): say so now
    // rather than mint a permission that never works.
    if permissions.create_repos && matches!(scope, Some(RepoScope::Repo(_))) {
        fields.insert(
            "create_repos".into(),
            "Creating repositories needs a token for all your repositories.".into(),
        );
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    let scope = scope.expect("validated");

    let secret = new_secret(SecretKind::Pat);
    let token = state
        .store
        .create_token(NewToken {
            user_id: &user.id,
            kind: TokenKind::Pat,
            name,
            secret_hash: &sha256_hex(&secret),
            last4: &last4(&secret),
            repo_scope: &scope,
            permissions,
            ttl: chrono::Duration::days(req.expires_in_days),
            max_lifetime: chrono::Duration::days(MAX_LIFETIME_DAYS),
            session_id: None,
        })
        .await?;
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: user.id.clone() },
        "token.create",
        Some(&user.id),
        json!({ "token": token.id, "name": token.name, "scope": token.repo_scope, "permissions": token.permissions, "expires_at": token.expires_at }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(CreatedToken {
            token: token_out(&state, token).await?,
            secret,
        }),
    ))
}

async fn own_token(state: &AppState, current: &CurrentUser, id: &str) -> ApiResult<Token> {
    state
        .store
        .token_of(&current.user.id, id)
        .await?
        .ok_or_else(|| ApiError::not_found("Token not found."))
}

/// Extends a live token by 30 days, keeping its secret, up to a year after it was created.
/// Needs step-up.
#[utoipa::path(
    post,
    path = "/user/tokens/{id}/renew",
    tag = "account",
    params(("id" = String, Path)),
    responses(
        (status = 200, body = TokenOut),
        (status = 403, description = "`step_up_required` or `session_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`token_inactive` (revoked or expired) or `max_lifetime` (a year old)", body = ErrorBody),
    )
)]
pub async fn renew(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<TokenOut>> {
    let token = own_token(&state, &current, &id).await?;
    step_up::require_session(&state, &current.session, &headers).await?;
    if !token.live_at(Utc::now()) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "token_inactive",
            "Only an active token can be renewed. Create a new one.",
        ));
    }
    let new_expiry = Ord::min(
        token.expires_at + chrono::Duration::days(RENEW_BY_DAYS),
        token.max_expires_at,
    );
    if new_expiry <= token.expires_at {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "max_lifetime",
            "This token has reached its one-year limit. Create a new one.",
        ));
    }
    if !state.store.renew_token(&token.id, new_expiry).await? {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "token_inactive",
            "Only an active token can be renewed. Create a new one.",
        ));
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: current.user.id.clone(),
        },
        "token.renew",
        Some(&current.user.id),
        json!({ "token": token.id, "expires_at": new_expiry }),
    )
    .await;
    let token = own_token(&state, &current, &id).await?;
    Ok(Json(token_out(&state, token).await?))
}

/// Revokes an active token (it stops working at once and stays listed as revoked), or removes
/// a revoked or expired one from the list.
#[utoipa::path(
    operation_id = "tokens_delete",
    delete,
    path = "/user/tokens/{id}",
    tag = "account",
    params(("id" = String, Path)),
    responses((status = 204), (status = 403, description = "`session_required`", body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub async fn delete(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let token = own_token(&state, &current, &id).await?;
    let action = if token.live_at(Utc::now()) && state.store.revoke_token(&token.id).await? {
        "token.revoke"
    } else if state.store.delete_dead_token(&token.id).await? {
        "token.delete"
    } else {
        // Revoked by a concurrent request a moment ago: it is gone either way.
        "token.revoke"
    };
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: current.user.id.clone(),
        },
        action,
        Some(&current.user.id),
        json!({ "token": token.id, "name": token.name }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
