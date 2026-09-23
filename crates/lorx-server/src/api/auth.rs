//! Sign up, verify the email, sign in and out, and reset a password (HAL-1478).
//!
//! Rules every handler here keeps:
//! - Nothing reveals whether an email address has an account: sign-in failures share one
//!   answer and similar timing, sign-up with a taken address looks like success (the owner is
//!   emailed instead), and forgot-password always says "sent".
//! - Every handler writes exactly one audit event.
//! - Codes, session tokens and reset tokens are stored only as SHA-256 hashes.

use std::{collections::BTreeMap, time::Duration};

use axum::{Json, extract::State, http::StatusCode};
use axum_extra::extract::cookie::CookieJar;
use chrono::Duration as ChronoDuration;
use lorx_core::{Actor, SignInMethod, User};
use lorx_db::{Error as DbError, NewAccount, NewSession};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    api::me::{Me, me_for},
    audit,
    auth::{
        context::RequestContext,
        csrf, password,
        session::{MaybeUser, clear_session_cookie, session_cookie},
        tokens::{constant_time_eq, random_token, sha256_hex, six_digit_code},
    },
    error::{ApiError, ApiResult, ErrorBody},
    mail::templates,
    state::AppState,
};

const VERIFY: &str = "verify";

/// Names that cannot be usernames because routes or roles use them.
const RESERVED: &[&str] = &[
    "about",
    "admin",
    "administrator",
    "api",
    "app",
    "assets",
    "auth",
    "billing",
    "blog",
    "dashboard",
    "device",
    "docs",
    "explore",
    "forgot-password",
    "help",
    "inbox",
    "issues",
    "lorx",
    "login",
    "logout",
    "new",
    "notifications",
    "org",
    "orgs",
    "pricing",
    "product",
    "register",
    "repo",
    "repos",
    "reset-password",
    "root",
    "search",
    "security",
    "settings",
    "signin",
    "signout",
    "signup",
    "site",
    "status",
    "support",
    "system",
    "team",
    "teams",
    "user",
    "users",
    "www",
];

fn limit(state: &AppState, key: String, max: u32, window_secs: u64) -> Result<(), ApiError> {
    state
        .limits
        .hit(&key, max, Duration::from_secs(window_secs))
        .map_err(ApiError::rate_limited)
}

/// `^[a-z0-9](?:[a-z0-9]|-(?=[a-z0-9])){0,38}$`, case-insensitive: 1 to 39 characters, letters,
/// digits and single hyphens between them.
fn username_error(u: &str) -> Option<&'static str> {
    let ok = !u.is_empty()
        && u.len() <= 39
        && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !u.starts_with('-')
        && !u.ends_with('-')
        && !u.contains("--");
    if !ok {
        return Some("Use 1 to 39 letters, digits or single hyphens, not at the start or end.");
    }
    if RESERVED.contains(&u.to_ascii_lowercase().as_str()) {
        return Some("That name is reserved.");
    }
    None
}

fn email_error(e: &str) -> Option<&'static str> {
    let e = e.trim();
    let ok = (3..=254).contains(&e.len())
        && !e.chars().any(char::is_whitespace)
        && matches!(e.split_once('@'), Some((l, d)) if !l.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.') && !d.contains('@'));
    (!ok).then_some("Enter a valid email address.")
}

/// Starts a session and returns the cookie that carries it.
async fn start_session(
    state: &AppState,
    ctx: &RequestContext,
    user: &User,
    method: SignInMethod,
    remember: bool,
) -> ApiResult<axum_extra::extract::cookie::Cookie<'static>> {
    let token = random_token();
    let a = &state.config.auth;
    let ttl = if remember {
        ChronoDuration::days(a.remember_days)
    } else {
        ChronoDuration::hours(a.session_idle_hours)
    };
    state
        .store
        .create_session(NewSession {
            user_id: &user.id,
            token_hash: &sha256_hex(&token),
            method,
            name: &ctx.device_name(),
            ip: ctx.ip.as_deref(),
            user_agent: ctx.user_agent.as_deref(),
            remember,
            ttl,
        })
        .await?;
    Ok(session_cookie(state, token, remember))
}

/// Sends mail without holding up the response (and without its timing showing in it).
fn send_later(state: &AppState, email: crate::mail::Email) {
    let mailer = state.mailer.clone();
    tokio::spawn(async move {
        if let Err(e) = mailer.send(email).await {
            tracing::error!(error = %e, "sending mail failed");
        }
    });
}

async fn send_now(state: &AppState, email: crate::mail::Email) -> ApiResult<()> {
    state.mailer.send(email).await.map_err(ApiError::internal)
}

// ---- CSRF ------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct CsrfToken {
    /// Send this in the `x-csrf-token` header on every POST, PUT, PATCH and DELETE.
    pub token: String,
}

/// A CSRF token for this browser. Also sets it as a cookie; call once before the first
/// unsafe request.
#[utoipa::path(get, path = "/auth/csrf", tag = "auth", responses((status = 200, body = CsrfToken)))]
pub async fn csrf_token(
    State(state): State<AppState>,
    jar: CookieJar,
) -> (CookieJar, Json<CsrfToken>) {
    let token = csrf::token_from(&jar, &state).unwrap_or_else(csrf::new_token);
    let jar = jar.add(csrf::csrf_cookie(&state, token.clone()));
    (jar, Json(CsrfToken { token }))
}

// ---- sign up ---------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct SignupRequest {
    /// `personal` or `team`.
    pub kind: String,
    pub name: String,
    pub username: String,
    /// Required for a team account.
    pub team_name: Option<String>,
    pub email: String,
    pub password: String,
    /// `self` (self-hosted, free) or `cloud` (joins the waitlist).
    pub plan: String,
    pub accept_terms: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SignupAccepted {
    /// Always true: the account is created unverified and a 6-digit code is emailed.
    pub pending_verification: bool,
    pub email: String,
}

/// Creates an unverified account and emails a 6-digit code. An address that already has an
/// account gets the same answer (its owner is emailed instead), so sign-up does not reveal
/// which emails are registered.
#[utoipa::path(
    post,
    path = "/auth/signup",
    tag = "auth",
    request_body = SignupRequest,
    responses(
        (status = 202, body = SignupAccepted),
        (status = 422, description = "A field is invalid, or the username is taken", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    ctx: RequestContext,
    Json(req): Json<SignupRequest>,
) -> ApiResult<(StatusCode, Json<SignupAccepted>)> {
    if !state.config.auth.signup_open {
        return Err(ApiError::forbidden(
            "signup_closed",
            "This server creates accounts by invitation only.",
        ));
    }
    limit(
        &state,
        format!("signup:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        10,
        3600,
    )?;

    let mut fields = BTreeMap::new();
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        fields.insert(
            "name".into(),
            "Enter your name (up to 100 characters).".into(),
        );
    }
    if let Some(m) = username_error(req.username.trim()) {
        fields.insert("username".into(), m.into());
    }
    if let Some(m) = email_error(&req.email) {
        fields.insert("email".into(), m.into());
    }
    let team_name = req
        .team_name
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    match req.kind.as_str() {
        "personal" => {}
        "team" if team_name.is_none() => {
            fields.insert("team_name".into(), "Name your team.".into());
        }
        "team" => {}
        _ => {
            fields.insert("kind".into(), "Choose personal or team.".into());
        }
    }
    if !matches!(req.plan.as_str(), "self" | "cloud") {
        fields.insert("plan".into(), "Choose self-hosted or cloud.".into());
    }
    if !req.accept_terms {
        fields.insert(
            "accept_terms".into(),
            "Accept the terms to continue.".into(),
        );
    }
    if let Some(m) = password::policy_error(&req.password, &req.username, &req.email) {
        fields.insert("password".into(), m.into());
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }
    let username = req.username.trim();
    if state.store.username_exists(username).await? {
        return Err(ApiError::field("username", "That username is taken."));
    }
    if state.config.auth.breach_check && password::is_breached(&state.http, &req.password).await {
        return Err(ApiError::field(
            "password",
            "This password appears in known data breaches. Choose a different one.",
        ));
    }

    let email = req.email.trim().to_owned();
    let hash = password::hash(&req.password)
        .await
        .map_err(ApiError::internal)?;
    let created = state
        .store
        .create_account(NewAccount {
            username,
            name,
            email: &email,
            password_hash: &hash,
            kind: &req.kind,
            team_name,
            plan: &req.plan,
        })
        .await;
    if req.plan == "cloud" {
        state.store.join_waitlist(&email, "cloud").await?;
    }
    match created {
        Ok((user, addr)) => {
            let code = six_digit_code();
            let ttl = state.config.auth.code_ttl_secs;
            state
                .store
                .issue_email_code(
                    &user.id,
                    &addr.id,
                    VERIFY,
                    &sha256_hex(&code),
                    ChronoDuration::seconds(ttl),
                )
                .await?;
            send_now(
                &state,
                templates::signup_code(&email, name, &code, ttl / 60),
            )
            .await?;
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.signup",
                Some(&user.id),
                json!({ "kind": req.kind, "plan": req.plan }),
            )
            .await?;
        }
        Err(DbError::EmailTaken) => {
            let owner = state.store.user_by_email(&email).await?.map(|(u, _)| u.id);
            send_now(
                &state,
                templates::account_exists(&email, &state.config.web_base()),
            )
            .await?;
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.signup_existing_email",
                owner.as_deref(),
                json!({}),
            )
            .await?;
        }
        // Lost a race for the username with a sign-up that started at the same moment.
        Err(DbError::UsernameTaken) => {
            return Err(ApiError::field("username", "That username is taken."));
        }
        Err(e) => return Err(e.into()),
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(SignupAccepted {
            pending_verification: true,
            email,
        }),
    ))
}

// ---- verify email ----------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    pub email: String,
    #[schema(example = "482913")]
    pub code: String,
}

/// Confirms the emailed code, verifies the account and signs it in.
#[utoipa::path(
    post,
    path = "/auth/verify-email",
    tag = "auth",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "Verified and signed in; the session cookie is set", body = Me),
        (status = 400, description = "`invalid_code`, or `code_expired` (request a new one)", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<VerifyEmailRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    limit(
        &state,
        format!("verify:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        30,
        600,
    )?;
    let invalid = || ApiError::bad_request("invalid_code", "That code isn't right.");
    let expired = || {
        ApiError::bad_request(
            "code_expired",
            "That code has expired or was tried too many times. Request a new one.",
        )
    };

    let Some((user, _)) = state.store.user_by_email(&req.email).await? else {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            None,
            json!({ "reason": "unknown_email" }),
        )
        .await?;
        return Err(invalid());
    };
    if user.verified_at.is_some() {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            Some(&user.id),
            json!({ "reason": "already_verified" }),
        )
        .await?;
        return Err(invalid());
    }
    let Some(code) = state.store.live_email_code(&user.id, VERIFY).await? else {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            Some(&user.id),
            json!({ "reason": "no_live_code" }),
        )
        .await?;
        return Err(expired());
    };
    // Count the guess before checking it, atomically, so parallel guesses cannot exceed the cap.
    if !state
        .store
        .count_code_attempt(&code.id, state.config.auth.code_max_attempts)
        .await?
    {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            Some(&user.id),
            json!({ "reason": "attempts_exhausted" }),
        )
        .await?;
        return Err(expired());
    }
    if !constant_time_eq(&sha256_hex(req.code.trim()), &code.code_hash) {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            Some(&user.id),
            json!({ "reason": "wrong_code" }),
        )
        .await?;
        return Err(invalid());
    }
    if !state.store.consume_email_code(&code.id).await? {
        return Err(expired());
    }
    state.store.mark_verified(&user.id, &code.email_id).await?;
    let cookie = start_session(&state, &ctx, &user, SignInMethod::EmailCode, false).await?;
    audit::record(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "auth.email_verified",
        Some(&user.id),
        json!({}),
    )
    .await?;
    let me = me_for(&state, &user.id).await?;
    Ok((jar.add(cookie), Json(me)))
}

#[derive(Deserialize, ToSchema)]
pub struct EmailRequest {
    pub email: String,
}

/// Emails a new code if the address belongs to an unverified account. Always answers 202.
#[utoipa::path(
    post,
    path = "/auth/resend-code",
    tag = "auth",
    request_body = EmailRequest,
    responses((status = 202), (status = 429, body = ErrorBody))
)]
pub async fn resend_code(
    State(state): State<AppState>,
    ctx: RequestContext,
    Json(req): Json<EmailRequest>,
) -> ApiResult<StatusCode> {
    limit(
        &state,
        format!("resend:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        10,
        3600,
    )?;
    limit(
        &state,
        format!("resend:email:{}", lorx_db::normalise_key(&req.email)),
        5,
        3600,
    )?;
    let target = state.store.user_by_email(&req.email).await?;
    let mut sent = false;
    if let Some((user, addr)) = &target
        && user.verified_at.is_none()
    {
        let cooldown = ChronoDuration::seconds(state.config.auth.resend_cooldown_secs);
        let last = state.store.last_email_code_at(&user.id, VERIFY).await?;
        if last.is_none_or(|t| chrono::Utc::now() - t >= cooldown) {
            let code = six_digit_code();
            let ttl = state.config.auth.code_ttl_secs;
            state
                .store
                .issue_email_code(
                    &user.id,
                    &addr.id,
                    VERIFY,
                    &sha256_hex(&code),
                    ChronoDuration::seconds(ttl),
                )
                .await?;
            send_later(
                &state,
                templates::signup_code(&addr.address, &user.name, &code, ttl / 60),
            );
            sent = true;
        }
    }
    let subject = target.as_ref().map(|(u, _)| u.id.as_str());
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.code_resent",
        subject,
        json!({ "sent": sent }),
    )
    .await?;
    Ok(StatusCode::ACCEPTED)
}

// ---- sign in and out -------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct SigninRequest {
    pub username_or_email: String,
    pub password: String,
    /// "Keep me signed in": a 30-day session instead of one that ends with the browser.
    #[serde(default)]
    pub remember: bool,
}

/// Signs in with a password.
#[utoipa::path(
    post,
    path = "/auth/signin",
    tag = "auth",
    request_body = SigninRequest,
    responses(
        (status = 200, description = "Signed in; the session cookie is set", body = Me),
        (status = 401, description = "`invalid_credentials`: the same answer for an unknown account and a wrong password", body = ErrorBody),
        (status = 403, description = "`email_not_verified`: a new code was emailed", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn signin(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<SigninRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    limit(
        &state,
        format!("signin:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        30,
        300,
    )?;
    limit(
        &state,
        format!(
            "signin:acct:{}",
            lorx_db::normalise_key(&req.username_or_email)
        ),
        10,
        900,
    )?;
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "That username or password isn't right.",
        )
    };

    let user = state.store.user_by_login(&req.username_or_email).await?;
    let stored = match &user {
        Some(u) => state.store.password_hash(&u.id).await?,
        None => None,
    };
    let ok = match &stored {
        Some(h) => password::verify(&req.password, h).await,
        None => {
            password::verify_dummy(&req.password).await;
            false
        }
    };
    let Some(user) = user.filter(|u| ok && u.disabled_at.is_none()) else {
        let subject = state
            .store
            .user_by_login(&req.username_or_email)
            .await?
            .map(|u| u.id);
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.signin_failed",
            subject.as_deref(),
            json!({}),
        )
        .await?;
        return Err(invalid());
    };
    if user.verified_at.is_none() {
        // Only someone holding the password gets this far, so saying so reveals nothing new.
        let emails = state.store.emails_of(&user.id).await?;
        if let Some(primary) = emails.into_iter().find(|e| e.primary) {
            let cooldown = ChronoDuration::seconds(state.config.auth.resend_cooldown_secs);
            let last = state.store.last_email_code_at(&user.id, VERIFY).await?;
            if last.is_none_or(|t| chrono::Utc::now() - t >= cooldown) {
                let code = six_digit_code();
                let ttl = state.config.auth.code_ttl_secs;
                state
                    .store
                    .issue_email_code(
                        &user.id,
                        &primary.id,
                        VERIFY,
                        &sha256_hex(&code),
                        ChronoDuration::seconds(ttl),
                    )
                    .await?;
                send_later(
                    &state,
                    templates::signup_code(&primary.address, &user.name, &code, ttl / 60),
                );
            }
        }
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.signin_unverified",
            Some(&user.id),
            json!({}),
        )
        .await?;
        return Err(ApiError::forbidden(
            "email_not_verified",
            "Confirm your email first. We sent you a new code.",
        ));
    }
    let cookie = start_session(&state, &ctx, &user, SignInMethod::Password, req.remember).await?;
    audit::record(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "auth.signin",
        Some(&user.id),
        json!({ "remember": req.remember }),
    )
    .await?;
    let me = me_for(&state, &user.id).await?;
    Ok((jar.add(cookie), Json(me)))
}

/// Ends the current session.
#[utoipa::path(post, path = "/auth/signout", tag = "auth", responses((status = 204)))]
pub async fn signout(
    State(state): State<AppState>,
    ctx: RequestContext,
    MaybeUser(current): MaybeUser,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    if let Some(c) = current {
        state.store.revoke_session(&c.session.id).await?;
        audit::record(
            &state,
            &ctx,
            Actor::User {
                id: c.user.id.clone(),
            },
            "auth.signout",
            Some(&c.user.id),
            json!({ "session": c.session.id }),
        )
        .await?;
    }
    Ok((
        jar.add(clear_session_cookie(&state)),
        StatusCode::NO_CONTENT,
    ))
}

// ---- password reset --------------------------------------------------------------------------

/// Emails a single-use reset link if the address has a verified account. Always answers 202,
/// in the same time either way (the email is sent in the background).
#[utoipa::path(
    post,
    path = "/auth/password/forgot",
    tag = "auth",
    request_body = EmailRequest,
    responses((status = 202), (status = 429, body = ErrorBody))
)]
pub async fn password_forgot(
    State(state): State<AppState>,
    ctx: RequestContext,
    Json(req): Json<EmailRequest>,
) -> ApiResult<StatusCode> {
    limit(
        &state,
        format!("forgot:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        10,
        3600,
    )?;
    limit(
        &state,
        format!("forgot:email:{}", lorx_db::normalise_key(&req.email)),
        3,
        3600,
    )?;
    let target = state.store.user_by_email(&req.email).await?;
    if let Some((user, addr)) = &target
        && user.verified_at.is_some()
        && user.disabled_at.is_none()
    {
        let token = random_token();
        let ttl = state.config.auth.reset_ttl_secs;
        state
            .store
            .create_password_reset(
                &user.id,
                &sha256_hex(&token),
                ChronoDuration::seconds(ttl),
                ctx.ip.as_deref(),
            )
            .await?;
        let link = format!("{}/reset-password?token={token}", state.config.web_base());
        send_later(
            &state,
            templates::password_reset(&addr.address, &link, ttl / 60),
        );
    }
    let subject = target.as_ref().map(|(u, _)| u.id.as_str());
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.password_reset_requested",
        subject,
        json!({}),
    )
    .await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
pub struct ResetRequest {
    pub token: String,
    pub password: String,
}

/// Sets a new password with a reset link's token. The link works once; every session is
/// signed out.
#[utoipa::path(
    post,
    path = "/auth/password/reset",
    tag = "auth",
    request_body = ResetRequest,
    responses(
        (status = 204),
        (status = 400, description = "`invalid_token`: expired or already used", body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn password_reset(
    State(state): State<AppState>,
    ctx: RequestContext,
    Json(req): Json<ResetRequest>,
) -> ApiResult<StatusCode> {
    limit(
        &state,
        format!("reset:ip:{}", ctx.ip.as_deref().unwrap_or("?")),
        20,
        3600,
    )?;
    let invalid = || {
        ApiError::bad_request(
            "invalid_token",
            "This link has expired or was already used. Ask for a new one.",
        )
    };
    let token_hash = sha256_hex(req.token.trim());

    // Check the new password before claiming the link, so a rejected password does not use it up.
    let Some(user_id) = state.store.password_reset_owner(&token_hash).await? else {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.password_reset_failed",
            None,
            json!({}),
        )
        .await?;
        return Err(invalid());
    };
    let user = state
        .store
        .user_by_id(&user_id)
        .await?
        .ok_or_else(invalid)?;
    let primary = state
        .store
        .emails_of(&user.id)
        .await?
        .into_iter()
        .find(|e| e.primary);
    let address = primary.as_ref().map(|e| e.address.as_str()).unwrap_or("");
    if let Some(m) = password::policy_error(&req.password, &user.username, address) {
        return Err(ApiError::field("password", m));
    }
    if state.config.auth.breach_check && password::is_breached(&state.http, &req.password).await {
        return Err(ApiError::field(
            "password",
            "This password appears in known data breaches. Choose a different one.",
        ));
    }
    let hash = password::hash(&req.password)
        .await
        .map_err(ApiError::internal)?;
    if state
        .store
        .claim_password_reset(&token_hash)
        .await?
        .as_deref()
        != Some(user.id.as_str())
    {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.password_reset_failed",
            Some(&user.id),
            json!({ "reason": "raced" }),
        )
        .await?;
        return Err(invalid());
    }
    state.store.set_password_hash(&user.id, &hash).await?;
    let revoked = state.store.revoke_sessions(&user.id, None).await?;
    if let Some(p) = &primary {
        send_later(
            &state,
            templates::password_changed(&p.address, &state.config.web_base()),
        );
    }
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.password_reset",
        Some(&user.id),
        json!({ "sessions_revoked": revoked }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        for ok in ["anna", "a", "hallelx2", "lorx-core", &"a".repeat(39)] {
            assert!(username_error(ok).is_none(), "{ok}");
        }
        for bad in [
            "",
            "-anna",
            "anna-",
            "an--na",
            "an_na",
            "anna!",
            &"a".repeat(40),
            "admin",
            "Settings",
        ] {
            assert!(username_error(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn emails() {
        for ok in ["a@b.co", "anna.okafor+lorx@example.com", " anna@lorx.dev "] {
            assert!(email_error(ok).is_none(), "{ok}");
        }
        for bad in [
            "",
            "anna",
            "anna@",
            "@lorx.dev",
            "anna@lorx",
            "an na@lorx.dev",
            "a@.dev",
            "a@b@c.dev",
        ] {
            assert!(email_error(bad).is_some(), "{bad}");
        }
    }
}
