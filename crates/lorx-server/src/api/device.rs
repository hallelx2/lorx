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
use lorx_core::{Actor, Level, Permissions};
use lorx_db::{
    DeviceAuthorization, DeviceClient, DeviceStatus, NewDeviceAuthorization, NewDeviceSession,
    NewDeviceTokens, Poll, Refresh,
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

// ---- what a device says about itself --------------------------------------------------------

/// The name the approval page shows for a client: from the server's own registry, never from the
/// device, so a request cannot present itself as some other program.
fn client_display_name(client_id: &str) -> String {
    match client_id {
        "bit" => "bit".into(),
        "lorx-mobile" => "Lorx for mobile".into(),
        other => other.into(),
    }
}

/// Keeps only characters in `allowed`, up to `max`: device-supplied text is shown to the person
/// approving, so no control, bidirectional or zero-width characters that could make it read as
/// something else.
fn clean(text: &str, max: usize, allowed: impl Fn(char) -> bool) -> String {
    text.chars()
        .filter(|c| allowed(*c))
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn clean_client(client_id: &str, info: ClientInfo) -> DeviceClient {
    DeviceClient {
        id: client_id.to_owned(),
        name: client_display_name(client_id),
        version: clean(&info.version, 32, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-')
        }),
        host: clean(&info.host, 63, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')
        }),
        os: clean(&info.os, 32, |c| {
            c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '(' | ')')
        }),
        arch: clean(&info.arch, 16, |c| c.is_ascii_alphanumeric() || c == '_'),
    }
}

// ---- 1. the device asks for a code -------------------------------------------------------

#[derive(Deserialize, ToSchema, Default)]
pub struct ClientInfo {
    // A `name` the device sends is ignored: the name shown comes from `client_id`.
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
    /// JSON form: what the device says about itself (its name is taken from `client_id`).
    pub client: Option<ClientInfo>,
    /// Form-encoded equivalents of `client`.
    pub client_version: Option<String>,
    pub client_host: Option<String>,
    pub client_os: Option<String>,
    pub client_arch: Option<String>,
    /// The device's public SSH key (`ssh-ed25519 AAAA…`), offered for signing commits. The
    /// approval page shows its fingerprint and the person decides whether to add it.
    pub ssh_signing_key: Option<String>,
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
    let mut info = req.client.unwrap_or_default();
    let pick = |a: &mut String, b: Option<String>| {
        if a.is_empty() {
            *a = b.unwrap_or_default();
        }
    };
    pick(&mut info.version, req.client_version);
    pick(&mut info.host, req.client_host);
    pick(&mut info.os, req.client_os);
    pick(&mut info.arch, req.client_arch);
    let client = clean_client(&req.client_id, info);
    let key = match req
        .ssh_signing_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(text) => {
            Some(parse_signing_key(text).map_err(|m| OAuthError::new("invalid_request", m))?)
        }
        None => None,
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
                scopes: &clean(req.scope.as_deref().unwrap_or(""), 200, |c| {
                    c.is_ascii_graphic() || c == ' '
                }),
                ip: ctx.ip.as_deref(),
                ttl: chrono::Duration::seconds(a.device_code_ttl_secs),
                interval_secs: a.device_poll_interval_secs,
                ssh_key: key.as_ref().map(|(k, f)| (k.as_str(), f.as_str())),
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
    /// Whether approving added the device's SSH key for signing.
    pub ssh_key_added: bool,
}

/// A fresh access and refresh token: the secrets for the device, and their hashes for the store.
struct Minted {
    access: String,
    refresh: String,
    access_hash: String,
    access_last4: String,
    refresh_hash: String,
}

fn mint() -> Minted {
    let access = new_secret(SecretKind::Access);
    let refresh = new_secret(SecretKind::Refresh);
    Minted {
        access_hash: sha256_hex(&access),
        access_last4: last4(&access),
        refresh_hash: sha256_hex(&refresh),
        access,
        refresh,
    }
}

fn device_tokens<'a>(state: &AppState, m: &'a Minted, permissions: &'a str) -> NewDeviceTokens<'a> {
    let a = &state.config.auth;
    NewDeviceTokens {
        access_hash: &m.access_hash,
        access_last4: &m.access_last4,
        access_ttl: chrono::Duration::seconds(a.access_token_ttl_secs),
        permissions,
        refresh_hash: &m.refresh_hash,
        refresh_ttl: chrono::Duration::days(a.refresh_token_ttl_days),
        session_max: chrono::Duration::days(a.device_session_max_days),
    }
}

fn device_name(c: &DeviceClient) -> String {
    let who = [c.name.as_str(), c.version.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if c.host.is_empty() {
        who
    } else {
        format!("{who} on {}", c.host)
    }
}

fn token_response(state: &AppState, m: Minted, ssh_key_added: bool) -> Response {
    let body = TokenResponse {
        access_token: m.access,
        token_type: "Bearer".into(),
        expires_in: state.config.auth.access_token_ttl_secs,
        refresh_token: m.refresh,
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
    let permissions = serde_json::to_string(&device_permissions()).expect("permissions serialise");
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
                Poll::Approved(d) => {
                    let minted = mint();
                    let name = device_name(&d.client);
                    let session = state
                        .store
                        .finish_device_signin(
                            &d,
                            NewDeviceSession {
                                name: &name,
                                ip: d.ip.as_deref().or(ctx.ip.as_deref()),
                                user_agent: &format!("{} {}", d.client.os, d.client.arch),
                                // Device sessions are reached through their tokens, never a
                                // cookie: this hash matches no secret anyone holds.
                                token_hash: &sha256_hex(&random_token()),
                            },
                            device_tokens(&state, &minted, &permissions),
                        )
                        .await?
                        .ok_or_else(|| {
                            OAuthError::new("invalid_grant", "Unknown or already used device code.")
                        })?;
                    let user_id = session.user_id.clone();
                    audit::record_after(
                        &state,
                        &ctx,
                        Actor::User {
                            id: user_id.clone(),
                        },
                        "auth.device_signin",
                        Some(&user_id),
                        json!({ "session": session.id, "device": name, "client": d.client.id }),
                    )
                    .await;
                    Ok(token_response(&state, minted, d.ssh_key_added))
                }
            }
        }
        "refresh_token" => {
            let refresh = req
                .refresh_token
                .ok_or_else(|| OAuthError::new("invalid_request", "refresh_token is required."))?;
            let minted = mint();
            match state
                .store
                .rotate_refresh_token(
                    &sha256_hex(&refresh),
                    chrono::Duration::seconds(state.config.auth.refresh_reuse_grace_secs),
                    device_tokens(&state, &minted, &permissions),
                )
                .await?
            {
                Refresh::Invalid => Err(OAuthError::new(
                    "invalid_grant",
                    "Unknown, expired or revoked refresh token.",
                )),
                Refresh::Reused {
                    user_id,
                    session_id,
                } => {
                    audit::record_after(
                        &state,
                        &ctx,
                        Actor::Anonymous,
                        "oauth.refresh_reused",
                        Some(&user_id),
                        json!({ "session": session_id, "revoked": true }),
                    )
                    .await;
                    Err(OAuthError::new(
                        "invalid_grant",
                        "This refresh token was already used; the device has been signed out.",
                    ))
                }
                Refresh::Rotated { .. } => Ok(token_response(&state, minted, false)),
            }
        }
        _ => Err(OAuthError::new(
            "unsupported_grant_type",
            "Use the device_code or refresh_token grant.",
        )),
    }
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
    ctx: RequestContext,
    OAuthBody(req): OAuthBody<RevokeRequest>,
) -> Result<StatusCode, OAuthError> {
    let hash = sha256_hex(req.token.trim());
    let session = match state.store.token_by_hash(&hash).await? {
        Some(t) if t.kind == lorx_core::TokenKind::Access => t.session_id,
        _ => state.store.refresh_token_session(&hash).await?,
    };
    if let Some(session_id) = session
        && let Some(s) = state.store.live_session(&session_id).await?
    {
        state.store.revoke_device_session(&session_id).await?;
        audit::record_after(
            &state,
            &ctx,
            Actor::User {
                id: s.user_id.clone(),
            },
            "oauth.revoke",
            Some(&s.user_id),
            json!({ "session": session_id, "device": s.name }),
        )
        .await;
    }
    Ok(StatusCode::OK)
}

// ---- 2. the person approves or denies ----------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct DeviceClientOut {
    pub id: String,
    /// From the server's registry of clients, not from the device.
    pub name: String,
    /// The rest is what the device says about itself.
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
    /// Whether it came from the same address as you. If not, and you did not just run
    /// `bit auth login` somewhere else, someone may be trying to get you to approve their device.
    pub same_address_as_you: bool,
    /// The SHA-256 fingerprint of the SSH key the device offers for signing, if any.
    pub ssh_key_fingerprint: Option<String>,
}

fn out(d: &DeviceAuthorization, viewer_ip: Option<&str>) -> DeviceRequestOut {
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
        same_address_as_you: d.ip.is_some() && d.ip.as_deref() == viewer_ip,
        ip: d.ip.clone(),
        ssh_key_fingerprint: d.ssh_key_fingerprint.clone(),
    }
}

/// Finds a waiting request by the code the person typed. Lookups are limited per account and
/// per address, so codes cannot be guessed.
async fn waiting(
    state: &AppState,
    ctx: &RequestContext,
    current: &CurrentUser,
    typed: &str,
) -> ApiResult<DeviceAuthorization> {
    let window = Duration::from_secs(900);
    state
        .limits
        .hit(&format!("device:lookup:{}", current.user.id), 20, window)
        .map_err(ApiError::rate_limited)?;
    state
        .limits
        .hit(
            &format!("device:lookupip:{}", limit_key_for_ip(ctx.ip.as_deref())),
            60,
            window,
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
    ctx: RequestContext,
    current: CurrentUser,
    Path(code): Path<String>,
) -> ApiResult<Json<DeviceRequestOut>> {
    let d = waiting(&state, &ctx, &current, &code).await?;
    Ok(Json(out(&d, ctx.ip.as_deref())))
}

#[derive(Deserialize, ToSchema)]
pub struct ApproveRequest {
    /// Add the SSH key the device offered for signing (true by default; ignored if it offered
    /// none).
    #[serde(default = "yes")]
    pub add_ssh_key: bool,
}

fn yes() -> bool {
    true
}

impl Default for ApproveRequest {
    fn default() -> Self {
        Self { add_ssh_key: true }
    }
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
    // Canonical form without the comment: the comment is the device's own text.
    let mut key = key;
    key.set_comment("");
    let canonical = key
        .to_openssh()
        .map_err(|_| "That is not an SSH public key.")?;
    Ok((canonical, key.fingerprint(HashAlg::Sha256).to_string()))
}

/// Approves a waiting device (needs step-up), adding the SSH key it offered unless told not to.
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
    let d = waiting(&state, &ctx, &current, &code).await?;
    step_up::require_session(&state, &current.session, &headers).await?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let title = if d.client.host.is_empty() {
        device_name(&d.client)
    } else {
        d.client.host.clone()
    };
    let Some(key_added) = state
        .store
        .approve_device(&d.id, &current.user.id, req.add_ssh_key, &title)
        .await?
    else {
        return Err(ApiError::not_found(
            "That code doesn't match a waiting device.",
        ));
    };
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: current.user.id.clone() },
        "device.approve",
        Some(&current.user.id),
        json!({ "device": device_name(&d.client), "client": d.client.id, "from_ip": d.ip, "ssh_key_added": key_added.then_some(&d.ssh_key_fingerprint) }),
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
    let d = waiting(&state, &ctx, &current, &code).await?;
    if !state.store.deny_device(&d.id).await? {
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
    fn device_text_is_cleaned() {
        let c = clean_client(
            "bit",
            ClientInfo {
                version: "0.3.1\u{202E}".into(),
                host: "evil\u{202E}\u{200B}\nhost name".into(),
                os: "macOS 15\u{0007}".into(),
                arch: "arm64".into(),
            },
        );
        assert_eq!(c.name, "bit", "the name comes from the registry");
        assert_eq!(c.version, "0.3.1");
        assert_eq!(c.host, "evilhostname");
        assert_eq!(c.os, "macOS 15");
    }

    #[test]
    fn signing_keys_are_parsed_and_fingerprinted() {
        let ed = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl laptop";
        let (canonical, fp) = parse_signing_key(ed).unwrap();
        assert!(canonical.starts_with("ssh-ed25519 AAAA"));
        assert!(
            !canonical.contains("laptop"),
            "the device's comment is dropped"
        );
        assert!(fp.starts_with("SHA256:"), "{fp}");
        assert!(parse_signing_key("ssh-ed25519 not-base64").is_err());
        assert!(parse_signing_key("hello").is_err());
    }
}
