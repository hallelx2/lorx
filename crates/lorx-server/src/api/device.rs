//! The device flow (HAL-1480, RFC 8628): how `bit auth login` and the phone app sign in.
//!
//! 1. The device asks for a code: `POST /oauth/device/code` → a secret `device_code` it keeps,
//!    and a short `user_code` (`WDJB-MJHT`) the person types at `/device`.
//! 2. The person, signed in in a browser, looks at the request (`GET /device/{code}`) and
//!    approves it (with step-up) or denies it.
//! 3. The device polls `POST /oauth/token` until then, and receives an access token (an hour)
//!    and a refresh token. Approval creates a named session ("bit 0.3.1 on hallelx2-mbp").
//!
//! Refresh tokens rotate on every use and belong to a family: presenting one that was already
//! used revokes the family and its session, so a stolen token dies the moment either party
//! uses it after the other. The OAuth endpoints answer errors in RFC 6749's shape
//! (`{ "error", "error_description" }`), which OAuth clients expect, rather than Lorx's own.
//!
//! A device token can clone and push, open and update change requests, run reviews and ci and
//! read logs, and add the device's SSH signing key at approval. It can never change settings,
//! secrets or access: those need a browser session.

use std::time::Duration;

use axum::{
    Form, Json,
    extract::{FromRequest, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, Level, Permissions, RepoScope, SignInMethod, TokenKind};
use lorx_db::{
    DeviceAuthorization, DeviceClient, DeviceStatus, NewDeviceAuthorization, NewSession, NewSshKey,
    NewToken, Poll, Refresh,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    audit,
    auth::{
        context::{RequestContext, limit_key_for_ip},
        session::CurrentUser,
        step_up,
        tokens::{SecretKind, last4, new_secret, random_token, sha256_hex},
    },
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

/// No vowels (RFC 8628 §6.1): a code cannot spell a word, and is easy to read aloud.
const USER_CODE_ALPHABET: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";
const USER_CODE_LEN: usize = 8;
const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// What a device token may do: everything a developer's machine needs, nothing that changes
/// the account.
pub fn device_permissions() -> Permissions {
    Permissions {
        code: Level::Write,
        change_requests: Level::Write,
        issues: Level::Read,
        runs: Level::Write,
        releases: Level::Read,
    }
}

const CAPABILITIES: &[&str] = &[
    "code:write",
    "change_requests:write",
    "review",
    "runs:write",
    "ssh_signing_key",
];
const CANNOT: &[&str] = &["settings", "secrets", "access"];

fn new_user_code() -> String {
    (0..USER_CODE_LEN)
        .map(|_| {
            loop {
                // 240 = 12 × 20: rejection sampling keeps every letter equally likely.
                let b = rand::random::<u8>();
                if b < 240 {
                    return USER_CODE_ALPHABET[(b % 20) as usize] as char;
                }
            }
        })
        .collect()
}

/// `WDJBMJHT` → `WDJB-MJHT`
pub fn display_code(code: &str) -> String {
    format!("{}-{}", &code[..4], &code[4..])
}

/// What a person typed, as stored: upper case, no dash or spaces. `None` if it cannot be a code.
fn normalise_code(typed: &str) -> Option<String> {
    let code: String = typed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == USER_CODE_LEN && code.bytes().all(|b| USER_CODE_ALPHABET.contains(&b)))
        .then_some(code)
}

// ---- OAuth plumbing ----------------------------------------------------------------------

/// An RFC 6749 §5.2 error.
pub struct OAuthError {
    status: StatusCode,
    error: &'static str,
    description: String,
}

impl OAuthError {
    fn new(error: &'static str, description: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            error,
            description: description.into(),
        }
    }
}

impl IntoResponse for OAuthError {
    fn into_response(self) -> Response {
        let mut res = (
            self.status,
            Json(json!({ "error": self.error, "error_description": self.description })),
        )
            .into_response();
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        res
    }
}

impl From<ApiError> for OAuthError {
    fn from(e: ApiError) -> Self {
        let status = e.status();
        let error = if status == StatusCode::TOO_MANY_REQUESTS {
            "slow_down"
        } else {
            "server_error"
        };
        Self {
            status,
            error,
            description: e.code().to_owned(),
        }
    }
}

impl From<lorx_db::Error> for OAuthError {
    fn from(e: lorx_db::Error) -> Self {
        ApiError::from(e).into()
    }
}

/// A body as RFC 6749 sends it (`application/x-www-form-urlencoded`), or as JSON.
pub struct OAuthBody<T>(pub T);

impl<T: DeserializeOwned + Send + 'static, S: Send + Sync> FromRequest<S> for OAuthBody<T> {
    type Rejection = OAuthError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let form = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/x-www-form-urlencoded"));
        let parsed = if form {
            Form::<T>::from_request(req, state)
                .await
                .map(|Form(t)| t)
                .map_err(|e| e.body_text())
        } else {
            Json::<T>::from_request(req, state)
                .await
                .map(|Json(t)| t)
                .map_err(|e| e.body_text())
        };
        parsed
            .map(OAuthBody)
            .map_err(|e| OAuthError::new("invalid_request", e))
    }
}

// ---- 1. the device asks for a code -------------------------------------------------------

#[derive(Deserialize, ToSchema, Default)]
pub struct ClientInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
}

#[derive(Deserialize, ToSchema)]
pub struct DeviceCodeRequest {
    /// `bit` or `lorx-mobile`.
    pub client_id: String,
    /// Space-separated scopes requested. Informational: a device always receives the device
    /// capabilities (see the module docs).
    pub scope: Option<String>,
    /// JSON form: what the device says about itself.
    pub client: Option<ClientInfo>,
    /// Form-encoded equivalents of `client`.
    pub client_name: Option<String>,
    pub client_version: Option<String>,
    pub client_host: Option<String>,
    pub client_os: Option<String>,
    pub client_arch: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct DeviceCodeResponse {
    /// Secret: keep it on the device and poll with it.
    pub device_code: String,
    /// Show this: `WDJB-MJHT`.
    pub user_code: String,
    pub verification_uri: String,
    /// The same page with the code filled in.
    pub verification_uri_complete: String,
    pub expires_in: i64,
    /// Poll no more often than this many seconds.
    pub interval: i32,
}

/// Starts a device sign-in (RFC 8628 §3.1).
#[utoipa::path(
    post,
    path = "/oauth/device/code",
    tag = "oauth",
    request_body = DeviceCodeRequest,
    responses((status = 200, body = DeviceCodeResponse), (status = 400, description = "RFC 6749 error: `invalid_client`, `invalid_request`"))
)]
pub async fn device_code(
    State(state): State<AppState>,
    ctx: RequestContext,
    OAuthBody(req): OAuthBody<DeviceCodeRequest>,
) -> Result<Json<DeviceCodeResponse>, OAuthError> {
    state
        .limits
        .hit_or_pass(
            &format!("oauth:device:{}", limit_key_for_ip(ctx.ip.as_deref())),
            30,
            Duration::from_secs(3600),
        )
        .map_err(|w| OAuthError::from(ApiError::rate_limited(w)))?;
    if !state.config.auth.oauth_clients.contains(&req.client_id) {
        return Err(OAuthError::new("invalid_client", "Unknown client_id."));
    }
    let info = req.client.unwrap_or_default();
    let pick = |a: String, b: Option<String>| {
        if a.is_empty() {
            b.unwrap_or_default()
        } else {
            a
        }
    };
    let client = DeviceClient {
        id: req.client_id.clone(),
        name: pick(info.name, req.client_name),
        version: pick(info.version, req.client_version),
        host: pick(info.host, req.client_host),
        os: pick(info.os, req.client_os),
        arch: pick(info.arch, req.client_arch),
    };
    let a = &state.config.auth;
    let device_code = random_token();
    // A user code collision is astronomically unlikely but possible: draw again.
    for _ in 0..5 {
        let user_code = new_user_code();
        let created = state
            .store
            .create_device_authorization(NewDeviceAuthorization {
                device_code_hash: &sha256_hex(&device_code),
                user_code: &user_code,
                client: &client,
                scopes: req.scope.as_deref().unwrap_or(""),
                ip: ctx.ip.as_deref(),
                ttl: chrono::Duration::seconds(a.device_code_ttl_secs),
                interval_secs: a.device_poll_interval_secs,
            })
            .await?;
        if let Some(d) = created {
            let shown = display_code(&d.user_code);
            let uri = format!("{}/device", state.config.web_base());
            return Ok(Json(DeviceCodeResponse {
                device_code,
                verification_uri_complete: format!("{uri}?code={shown}"),
                verification_uri: uri,
                user_code: shown,
                expires_in: a.device_code_ttl_secs,
                interval: d.interval_secs,
            }));
        }
    }
    Err(OAuthError::new(
        "server_error",
        "Could not allocate a code; try again.",
    ))
}

// ---- 3. the device polls, or refreshes ---------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct TokenRequest {
    /// `urn:ietf:params:oauth:grant-type:device_code` or `refresh_token`.
    pub grant_type: String,
    pub device_code: Option<String>,
    pub refresh_token: Option<String>,
    pub client_id: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct TokenResponse {
    /// `lorx_at_…`, for `Authorization: Bearer` and as the git password.
    pub access_token: String,
    /// `Bearer`
    pub token_type: String,
    pub expires_in: i64,
    /// `lorx_rt_…`: exchange it for a new pair before or after the access token expires.
    /// Single use.
    pub refresh_token: String,
    pub scope: String,
    /// Whether the device's SSH key was added for signing at approval.
    pub ssh_key_added: bool,
}

async fn issue_tokens(
    state: &AppState,
    user_id: &str,
    session_id: &str,
    family_id: &str,
    name: &str,
) -> Result<(String, String), OAuthError> {
    let a = &state.config.auth;
    let access = new_secret(SecretKind::Access);
    let ttl = chrono::Duration::seconds(a.access_token_ttl_secs);
    state
        .store
        .create_token(NewToken {
            user_id,
            kind: TokenKind::Access,
            name,
            secret_hash: &sha256_hex(&access),
            last4: &last4(&access),
            repo_scope: &RepoScope::AllMine,
            permissions: device_permissions(),
            ttl,
            max_lifetime: ttl,
            session_id: Some(session_id),
        })
        .await?;
    let refresh = new_secret(SecretKind::Refresh);
    let refresh_ttl = chrono::Duration::days(a.refresh_token_ttl_days);
    state
        .store
        .create_refresh_token(
            family_id,
            session_id,
            user_id,
            &sha256_hex(&refresh),
            refresh_ttl,
        )
        .await?;
    state
        .store
        .extend_session(session_id, Utc::now() + refresh_ttl)
        .await?;
    Ok((access, refresh))
}

fn device_name(c: &DeviceClient) -> String {
    let who = [c.name.as_str(), c.version.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let who = if who.is_empty() { c.id.clone() } else { who };
    if c.host.is_empty() {
        who
    } else {
        format!("{who} on {}", c.host)
    }
}

fn token_response(
    state: &AppState,
    access: String,
    refresh: String,
    ssh_key_added: bool,
) -> Response {
    let body = TokenResponse {
        access_token: access,
        token_type: "Bearer".into(),
        expires_in: state.config.auth.access_token_ttl_secs,
        refresh_token: refresh,
        scope: CAPABILITIES.join(" "),
        ssh_key_added,
    };
    let mut res = Json(body).into_response();
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    res
}

/// Exchanges a device code (RFC 8628 §3.4) or a refresh token (RFC 6749 §6) for tokens.
#[utoipa::path(
    post,
    path = "/oauth/token",
    tag = "oauth",
    request_body = TokenRequest,
    responses(
        (status = 200, body = TokenResponse),
        (status = 400, description = "RFC 6749/8628 error: `authorization_pending`, `slow_down`, `access_denied`, `expired_token`, `invalid_grant`, `unsupported_grant_type`"),
    )
)]
pub async fn token(
    State(state): State<AppState>,
    ctx: RequestContext,
    OAuthBody(req): OAuthBody<TokenRequest>,
) -> Result<Response, OAuthError> {
    if let Some(client) = &req.client_id
        && !state.config.auth.oauth_clients.contains(client)
    {
        return Err(OAuthError::new("invalid_client", "Unknown client_id."));
    }
    match req.grant_type.as_str() {
        DEVICE_CODE_GRANT => {
            let code = req
                .device_code
                .ok_or_else(|| OAuthError::new("invalid_request", "device_code is required."))?;
            match state.store.poll_device(&sha256_hex(&code)).await? {
                Poll::Unknown | Poll::AlreadyUsed => Err(OAuthError::new(
                    "invalid_grant",
                    "Unknown or already used device code.",
                )),
                Poll::Expired => Err(OAuthError::new(
                    "expired_token",
                    "The code expired. Start again.",
                )),
                Poll::SlowDown => Err(OAuthError::new(
                    "slow_down",
                    "Polling too fast: wait 5 seconds longer between polls.",
                )),
                Poll::Pending => Err(OAuthError::new(
                    "authorization_pending",
                    "Waiting for approval.",
                )),
                Poll::Denied => Err(OAuthError::new("access_denied", "The request was denied.")),
                Poll::Approved(d) => collect(&state, &ctx, &d).await,
            }
        }
        "refresh_token" => {
            let refresh = req
                .refresh_token
                .ok_or_else(|| OAuthError::new("invalid_request", "refresh_token is required."))?;
            match state.store.use_refresh_token(&sha256_hex(&refresh)).await? {
                Refresh::Invalid => Err(OAuthError::new(
                    "invalid_grant",
                    "Unknown, expired or revoked refresh token.",
                )),
                Refresh::Reused => {
                    audit::record_after(
                        &state,
                        &ctx,
                        Actor::Anonymous,
                        "oauth.refresh_reused",
                        None,
                        json!({}),
                    )
                    .await;
                    Err(OAuthError::new(
                        "invalid_grant",
                        "This refresh token was already used; the device has been signed out.",
                    ))
                }
                Refresh::Ok {
                    session_id,
                    user_id,
                    family_id,
                } => {
                    let name = state
                        .store
                        .live_session(&session_id)
                        .await?
                        .map(|s| s.name)
                        .unwrap_or_default();
                    let (access, refresh) =
                        issue_tokens(&state, &user_id, &session_id, &family_id, &name).await?;
                    Ok(token_response(&state, access, refresh, false))
                }
            }
        }
        _ => Err(OAuthError::new(
            "unsupported_grant_type",
            "Use the device_code or refresh_token grant.",
        )),
    }
}

/// Turns a freshly approved authorization into a device session and its first tokens.
async fn collect(
    state: &AppState,
    ctx: &RequestContext,
    d: &DeviceAuthorization,
) -> Result<Response, OAuthError> {
    let user_id = d
        .user_id
        .clone()
        .ok_or_else(|| OAuthError::new("invalid_grant", "Not approved."))?;
    let name = device_name(&d.client);
    let a = &state.config.auth;
    let session = state
        .store
        .create_session(NewSession {
            user_id: &user_id,
            // Device sessions are reached through their tokens, never a cookie: this hash
            // matches no secret anyone holds.
            token_hash: &sha256_hex(&random_token()),
            method: SignInMethod::DeviceCode,
            name: &name,
            ip: d.ip.as_deref().or(ctx.ip.as_deref()),
            user_agent: Some(&format!("{} {}", d.client.os, d.client.arch)),
            remember: true,
            ttl: chrono::Duration::days(a.refresh_token_ttl_days),
        })
        .await?;
    let family = lorx_db::new_id();
    let (access, refresh) = issue_tokens(state, &user_id, &session.id, &family, &name).await?;
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user_id.clone(),
        },
        "auth.device_signin",
        Some(&user_id),
        json!({ "session": session.id, "device": name, "client": d.client.id }),
    )
    .await;
    Ok(token_response(state, access, refresh, d.ssh_key.is_some()))
}

#[derive(Deserialize, ToSchema)]
pub struct RevokeRequest {
    /// An access or refresh token of this device.
    pub token: String,
}

/// Signs a device out (RFC 7009): revokes the session the token belongs to, with all its
/// tokens. Always answers 200, as the RFC asks, so it reveals nothing about the token.
#[utoipa::path(post, path = "/oauth/revoke", tag = "oauth", request_body = RevokeRequest, responses((status = 200)))]
pub async fn revoke(
    State(state): State<AppState>,
    OAuthBody(req): OAuthBody<RevokeRequest>,
) -> Result<StatusCode, OAuthError> {
    let hash = sha256_hex(req.token.trim());
    if let Some(t) = state.store.token_by_hash(&hash).await?
        && t.kind == TokenKind::Access
        && let Some(session) = t.session_id
    {
        state.store.revoke_device_session(&session).await?;
    } else if let Some(session) = state.store.refresh_token_session(&hash).await? {
        state.store.revoke_device_session(&session).await?;
    }
    Ok(StatusCode::OK)
}

// ---- 2. the person approves or denies ----------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct DeviceClientOut {
    pub id: String,
    pub name: String,
    pub version: String,
    pub host: String,
    pub os: String,
    pub arch: String,
}

#[derive(Serialize, ToSchema)]
pub struct DeviceRequestOut {
    /// `WDJB-MJHT`
    pub user_code: String,
    pub client: DeviceClientOut,
    /// What approving grants: `code:write`, `change_requests:write`, `review`, `runs:write`,
    /// `ssh_signing_key`.
    pub requested_capabilities: Vec<String>,
    /// What it can never do: `settings`, `secrets`, `access`.
    pub cannot: Vec<String>,
    pub asked_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// The address the request came from.
    pub ip: Option<String>,
}

fn out(d: &DeviceAuthorization) -> DeviceRequestOut {
    DeviceRequestOut {
        user_code: display_code(&d.user_code),
        client: DeviceClientOut {
            id: d.client.id.clone(),
            name: d.client.name.clone(),
            version: d.client.version.clone(),
            host: d.client.host.clone(),
            os: d.client.os.clone(),
            arch: d.client.arch.clone(),
        },
        requested_capabilities: CAPABILITIES.iter().map(|s| (*s).to_owned()).collect(),
        cannot: CANNOT.iter().map(|s| (*s).to_owned()).collect(),
        asked_at: d.created_at,
        expires_at: d.expires_at,
        ip: d.ip.clone(),
    }
}

/// Finds a waiting request by the code the person typed. Lookups are limited per account so
/// codes cannot be guessed.
async fn waiting(
    state: &AppState,
    current: &CurrentUser,
    typed: &str,
) -> ApiResult<DeviceAuthorization> {
    state
        .limits
        .hit(
            &format!("device:lookup:{}", current.user.id),
            20,
            Duration::from_secs(900),
        )
        .map_err(ApiError::rate_limited)?;
    let invalid = || ApiError::not_found("That code doesn't match a waiting device.");
    let code = normalise_code(typed).ok_or_else(invalid)?;
    let d = state
        .store
        .device_by_user_code(&code)
        .await?
        .ok_or_else(invalid)?;
    if d.status != DeviceStatus::Pending {
        return Err(invalid());
    }
    if d.expires_at <= Utc::now() {
        return Err(ApiError::new(
            StatusCode::GONE,
            "code_expired",
            "That code has expired. Run bit auth login again.",
        ));
    }
    Ok(d)
}

/// A device waiting for approval, by the code shown on it.
#[utoipa::path(
    get,
    path = "/device/{user_code}",
    tag = "oauth",
    params(("user_code" = String, Path)),
    responses(
        (status = 200, body = DeviceRequestOut),
        (status = 404, body = ErrorBody),
        (status = 410, description = "`code_expired`", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn show(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(code): Path<String>,
) -> ApiResult<Json<DeviceRequestOut>> {
    Ok(Json(out(&waiting(&state, &current, &code).await?)))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct ApproveRequest {
    /// The device's public SSH key (`ssh-ed25519 AAAA… comment`), to add for signing commits.
    pub ssh_signing_key: Option<String>,
}

/// A public key parsed and checked: its canonical text and SHA-256 fingerprint.
fn parse_signing_key(text: &str) -> Result<(String, String), &'static str> {
    use ssh_key::{Algorithm, HashAlg, PublicKey};
    let key = PublicKey::from_openssh(text.trim()).map_err(|_| "That is not an SSH public key.")?;
    match key.algorithm() {
        Algorithm::Ed25519
        | Algorithm::Ecdsa { .. }
        | Algorithm::SkEd25519
        | Algorithm::SkEcdsaSha2NistP256 => {}
        Algorithm::Rsa { .. } => {
            let bits = key
                .key_data()
                .rsa()
                .map(|k| k.n.as_positive_bytes().map_or(0, |b| b.len() * 8))
                .unwrap_or(0);
            if bits < 2048 {
                return Err("RSA keys must be at least 2048 bits.");
            }
        }
        _ => return Err("Use an Ed25519, ECDSA or RSA key."),
    }
    let canonical = key
        .to_openssh()
        .map_err(|_| "That is not an SSH public key.")?;
    Ok((canonical, key.fingerprint(HashAlg::Sha256).to_string()))
}

/// Approves a waiting device (needs step-up). Optionally adds its SSH key for signing.
#[utoipa::path(
    post,
    path = "/device/{user_code}/approve",
    tag = "oauth",
    params(("user_code" = String, Path)),
    request_body = ApproveRequest,
    responses(
        (status = 204),
        (status = 403, description = "`step_up_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 410, body = ErrorBody),
        (status = 422, description = "The SSH key is not usable", body = ErrorBody),
    )
)]
pub async fn approve(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(code): Path<String>,
    body: Option<Json<ApproveRequest>>,
) -> ApiResult<StatusCode> {
    let d = waiting(&state, &current, &code).await?;
    step_up::require_session(&state, &current.session, &headers).await?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let key = match req
        .ssh_signing_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(text) => {
            Some(parse_signing_key(text).map_err(|m| ApiError::field("ssh_signing_key", m))?)
        }
        None => None,
    };
    if !state
        .store
        .decide_device(
            &d.id,
            Some(&current.user.id),
            key.as_ref().map(|(k, _)| k.as_str()),
        )
        .await?
    {
        return Err(ApiError::not_found(
            "That code doesn't match a waiting device.",
        ));
    }
    if let Some((public_key, fingerprint)) = &key {
        let title = if d.client.host.is_empty() {
            device_name(&d.client)
        } else {
            d.client.host.clone()
        };
        state
            .store
            .add_ssh_key(NewSshKey {
                user_id: &current.user.id,
                kind: "signing",
                title: &title,
                public_key,
                fingerprint,
            })
            .await?;
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: current.user.id.clone() },
        "device.approve",
        Some(&current.user.id),
        json!({ "device": device_name(&d.client), "client": d.client.id, "from_ip": d.ip, "ssh_key": key.as_ref().map(|(_, f)| f) }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Denies a waiting device: its code stops working at once.
#[utoipa::path(
    post,
    path = "/device/{user_code}/deny",
    tag = "oauth",
    params(("user_code" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 410, body = ErrorBody))
)]
pub async fn deny(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    Path(code): Path<String>,
) -> ApiResult<StatusCode> {
    let d = waiting(&state, &current, &code).await?;
    if !state.store.decide_device(&d.id, None, None).await? {
        return Err(ApiError::not_found(
            "That code doesn't match a waiting device.",
        ));
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: current.user.id.clone(),
        },
        "device.deny",
        Some(&current.user.id),
        json!({ "device": device_name(&d.client), "from_ip": d.ip }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_codes_are_eight_consonants_and_normalise() {
        for _ in 0..200 {
            let c = new_user_code();
            assert_eq!(c.len(), 8);
            assert!(c.bytes().all(|b| USER_CODE_ALPHABET.contains(&b)));
            assert_eq!(
                normalise_code(&display_code(&c).to_lowercase()),
                Some(c.clone())
            );
        }
        assert_eq!(normalise_code("wdjb mjht"), Some("WDJBMJHT".into()));
        assert_eq!(normalise_code("AAAA-AAAA"), None, "vowels never appear");
        assert_eq!(normalise_code("WDJB-MJH"), None);
    }

    #[test]
    fn signing_keys_are_parsed_and_fingerprinted() {
        let ed = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl laptop";
        let (canonical, fp) = parse_signing_key(ed).unwrap();
        assert!(canonical.starts_with("ssh-ed25519 AAAA"));
        assert!(fp.starts_with("SHA256:"), "{fp}");
        assert!(parse_signing_key("ssh-ed25519 not-base64").is_err());
        assert!(parse_signing_key("hello").is_err());
    }
}
