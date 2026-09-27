//! SSH keys on your account (HAL-1485): list, add, rename or change what a key is for, remove.
//!
//! A key is for git over SSH (`auth`), for signing commits and tags (`signing`), or `both`.
//! Managing keys is account management, so it needs a browser session; adding one grants a
//! way to push, so it also needs step-up, and the account's owner is emailed. A pasted private
//! key is refused with its own error code, never stored, logged or echoed back.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::Actor;
use lorx_db::{AddKeyError, KeyUse, NewSshKey, SshKey};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    audit,
    auth::{context::RequestContext, session::CurrentUser, step_up},
    error::{ApiError, ApiResult, ErrorBody},
    mail::templates,
    ssh_keys::{self, KeyError},
    state::AppState,
};

const ADDS_PER_HOUR: u32 = 30;
/// Enough for anyone's machines; a bound on what one account can make the server hold.
const MAX_KEYS: usize = 100;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyUsage {
    /// Git over SSH.
    Auth,
    /// Signing commits and tags.
    Signing,
    Both,
}

impl From<KeyUsage> for KeyUse {
    fn from(u: KeyUsage) -> Self {
        match u {
            KeyUsage::Auth => KeyUse::Auth,
            KeyUsage::Signing => KeyUse::Signing,
            KeyUsage::Both => KeyUse::Both,
        }
    }
}

impl From<KeyUse> for KeyUsage {
    fn from(u: KeyUse) -> Self {
        match u {
            KeyUse::Auth => KeyUsage::Auth,
            KeyUse::Signing => KeyUsage::Signing,
            KeyUse::Both => KeyUsage::Both,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KeyOut {
    pub id: String,
    pub name: String,
    pub usage: KeyUsage,
    /// `ssh-ed25519`, `ecdsa-sha2-nistp256`, `ssh-rsa`, …
    pub algorithm: String,
    /// `SHA256:…`, as `ssh-keygen -lf` prints it.
    pub fingerprint: String,
    /// The public key, `<algorithm> <base64>`.
    pub public_key: String,
    pub created_at: DateTime<Utc>,
    /// Last used to push or fetch over SSH.
    pub last_used_at: Option<DateTime<Utc>>,
}

fn key_out(k: SshKey) -> KeyOut {
    KeyOut {
        algorithm: k
            .public_key
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned(),
        id: k.id,
        name: k.title,
        usage: k.usage.into(),
        fingerprint: k.fingerprint,
        public_key: k.public_key,
        created_at: k.created_at,
        last_used_at: k.last_used_at,
    }
}

#[derive(Serialize, ToSchema)]
pub struct KeyList {
    pub items: Vec<KeyOut>,
}

/// Your SSH keys, newest first.
#[utoipa::path(
    operation_id = "keys_list",
    get,
    path = "/user/keys",
    tag = "account",
    responses((status = 200, body = KeyList), (status = 401, body = ErrorBody), (status = 403, description = "`session_required`", body = ErrorBody))
)]
pub async fn list(State(state): State<AppState>, current: CurrentUser) -> ApiResult<Json<KeyList>> {
    let items = state
        .store
        .ssh_keys_of(&current.user.id)
        .await?
        .into_iter()
        .map(key_out)
        .collect();
    Ok(Json(KeyList { items }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewKeyRequest {
    /// A name for it. Defaults to the key's own comment.
    #[serde(default)]
    pub name: String,
    /// The public key: one line, as in `~/.ssh/id_ed25519.pub`.
    pub key: String,
    pub usage: KeyUsage,
}

fn check_name(name: &str, fields: &mut BTreeMap<String, String>) {
    if name.is_empty() || name.chars().count() > 100 {
        fields.insert("name".into(), "Name it (up to 100 characters).".into());
    } else if name.chars().any(char::is_control) {
        fields.insert("name".into(), "Use printable characters only.".into());
    }
}

/// Adds an SSH key. Needs step-up. The account's owner is emailed.
#[utoipa::path(
    operation_id = "keys_create",
    post,
    path = "/user/keys",
    tag = "account",
    request_body = NewKeyRequest,
    responses(
        (status = 201, body = KeyOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required` or `session_required`", body = ErrorBody),
        (status = 409, description = "`key_exists` (on this account) or `key_in_use` (on another)", body = ErrorBody),
        (status = 422, description = "`private_key` (a private key was pasted; nothing was stored) or `validation_failed`", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Json(req): Json<NewKeyRequest>,
) -> ApiResult<(StatusCode, Json<KeyOut>)> {
    step_up::require_session(&state, &current.session, &headers).await?;
    let user = &current.user;
    state
        .limits
        .hit(
            &format!("keys:add:{}", user.id),
            ADDS_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    let parsed = match ssh_keys::parse(&req.key) {
        Ok(k) => k,
        Err(e @ KeyError::PrivateKey) => {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "private_key",
                e.to_string(),
            )
            .with_field("key", &e.to_string()));
        }
        Err(e) => return Err(ApiError::field("key", &e.to_string())),
    };
    let name = match req.name.trim() {
        "" => parsed.comment.as_str(),
        n => n,
    };
    let mut fields = BTreeMap::new();
    check_name(name, &mut fields);
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    if state.store.ssh_keys_of(&user.id).await?.len() >= MAX_KEYS {
        return Err(ApiError::field(
            "key",
            &format!("An account can hold {MAX_KEYS} keys. Remove one you no longer use."),
        ));
    }
    let usage: KeyUse = req.usage.into();
    let key = match state
        .store
        .add_ssh_key(NewSshKey {
            user_id: &user.id,
            usage,
            title: name,
            public_key: &parsed.canonical,
            fingerprint: &parsed.fingerprint,
        })
        .await?
    {
        Ok(k) => k,
        Err(AddKeyError::AlreadyYours(existing)) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "key_exists",
                format!(
                    "You already added this key, as \u{201c}{}\u{201d}. Change what it is for there.",
                    existing.title
                ),
            ));
        }
        Err(AddKeyError::InUse) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "key_in_use",
                "This key is in use on another account. A key can belong to one account only: generate a new one for this account (ssh-keygen -t ed25519).",
            ));
        }
    };
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: user.id.clone() },
        "ssh_key.add",
        Some(&user.id),
        json!({ "key": key.id, "name": key.title, "usage": key.usage.as_str(), "fingerprint": key.fingerprint }),
    )
    .await;
    notify_key_added(&state, &user.id, &key).await?;
    Ok((StatusCode::CREATED, Json(key_out(key))))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateKeyRequest {
    pub name: Option<String>,
    pub usage: Option<KeyUsage>,
}

/// Renames a key or changes what it is for. Allowing git over SSH on a key that did not have
/// it needs step-up, as adding a key does.
#[utoipa::path(
    operation_id = "keys_update",
    patch,
    path = "/user/keys/{id}",
    tag = "account",
    params(("id" = String, Path)),
    request_body = UpdateKeyRequest,
    responses(
        (status = 200, body = KeyOut),
        (status = 403, description = "`step_up_required` or `session_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateKeyRequest>,
) -> ApiResult<Json<KeyOut>> {
    let user = &current.user;
    let key = state
        .store
        .ssh_key_of(&user.id, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("Key not found."))?;
    let name = req.name.as_deref().map(str::trim);
    if let Some(n) = name {
        let mut fields = BTreeMap::new();
        check_name(n, &mut fields);
        if !fields.is_empty() {
            return Err(ApiError::validation(fields));
        }
    }
    let usage: Option<KeyUse> = req.usage.map(Into::into);
    if usage.is_some_and(|u| u.authenticates() && !key.usage.authenticates()) {
        step_up::require_session(&state, &current.session, &headers).await?;
    }
    let updated = state
        .store
        .update_ssh_key(&user.id, &id, name, usage)
        .await?
        .ok_or_else(|| ApiError::not_found("Key not found."))?;
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: user.id.clone() },
        "ssh_key.update",
        Some(&user.id),
        json!({ "key": updated.id, "name": updated.title, "usage": updated.usage.as_str(), "was": { "name": key.title, "usage": key.usage.as_str() } }),
    )
    .await;
    // Now a way to push as this account: tell its owner, as adding a key does.
    if updated.usage.authenticates() && !key.usage.authenticates() {
        notify_key_added(&state, &user.id, &updated).await?;
    }
    Ok(Json(key_out(updated)))
}

/// Removes a key. It stops working for git over SSH at once, and commits it signed show as
/// unverified from then on.
#[utoipa::path(
    operation_id = "keys_delete",
    delete,
    path = "/user/keys/{id}",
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
    let user = &current.user;
    let key = state
        .store
        .ssh_key_of(&user.id, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("Key not found."))?;
    if !state.store.delete_ssh_key(&user.id, &id).await? {
        return Err(ApiError::not_found("Key not found."));
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "ssh_key.delete",
        Some(&user.id),
        json!({ "key": key.id, "name": key.title, "fingerprint": key.fingerprint }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// A new way to push or sign as this account: tell its owner, in case it was not them.
async fn notify_key_added(state: &AppState, user_id: &str, key: &SshKey) -> ApiResult<()> {
    if let Some(primary) = state
        .store
        .emails_of(user_id)
        .await?
        .into_iter()
        .find(|e| e.primary)
    {
        let mail = templates::ssh_key_added(
            &primary.address,
            &key.title,
            &key.fingerprint,
            key.usage.as_str(),
            &state.config.web_base(),
        );
        let mailer = state.mailer.clone();
        tokio::spawn(async move {
            if let Err(e) = mailer.send(mail).await {
                tracing::error!(error = %e, "sending mail failed");
            }
        });
    }
    Ok(())
}
