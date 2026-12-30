//! Sign up, verify the email, sign in and out, and reset a password (HAL-1478).
//!
//! **An account exists only once someone has proven its email address.** Sign-up records a
//! *pending* sign-up bound to the browser that made it: the browser holds a nonce cookie, and
//! the emailed code works only together with that nonce. Verification then creates the account
//! atomically; the first pending sign-up to prove an address (or claim a username) wins. So:
//! - nobody can squat a username or an address they have not proven;
//! - nobody can be pulled into an account someone else created with their address (the code
//!   in their inbox is useless without the other browser's nonce);
//! - nobody can burn or replace someone else's code: verify and resend act only on the pending
//!   sign-up this browser's nonce names.
//!
//! **Nothing reveals whether an address has an account.** Sign-in failures share one answer and
//! similar timing (a dummy argon2 verification when there is no user). Sign-up, resend-code and
//! forgot-password answer 202 whichever branch ran, set the same cookies, and send their mail in
//! the background so response time does not depend on it. Verify-email gives one answer to every
//! request whose nonce names no live sign-up.
//!
//! **Every request is audited**: the handler writes exactly one event, and a request refused
//! before the handler ran gets the fallback's (`audit::fallback`), at most one per endpoint,
//! source and error per minute so a flood cannot fill the table. Codes, session
//! tokens, nonces and reset tokens are stored only as SHA-256 hashes.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use chrono::Duration as ChronoDuration;
use lorx_core::{Actor, SignInMethod, User};
use lorx_db::{Error as DbError, NewPendingSignup, NewSession, PendingSignup};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    api::me::{Me, me_for},
    audit,
    auth::{
        context::{RequestContext, limit_key_for_ip},
        csrf, device, password,
        session::{CookieSession, clear_session_cookie, session_cookie},
        tokens::{constant_time_eq, random_token, sha256_hex, six_digit_code},
    },
    error::{ApiError, ApiResult, ErrorBody},
    mail::templates,
    state::AppState,
};

/// Sign-in attempts per login name per 15 minutes from browsers not known to the account.
const LOGIN_ATTEMPTS: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(900);
/// Sign-up mails (codes, or notices to an existing owner) to one address per hour: from one
/// source, and from everywhere. The first stops a single client flooding an inbox; the second,
/// much higher, bounds a distributed flood without letting one client block someone else's
/// sign-up.
const MAILS_PER_ADDRESS_PER_SOURCE: u32 = 5;
const MAILS_PER_ADDRESS: u32 = 50;

/// Names that are not usernames: the web app's own top-level routes (`/{owner}` lives beside them,
/// and one of these as an account would never be reachable), and words that would mislead.
/// `reserved_names_cover_the_web_app_routes` fails when the site gains a route not listed here.
const RESERVED: &[&str] = &[
    "about",
    "actions",
    "admin",
    "administrator",
    "agents",
    "api",
    "app",
    "assets",
    "auth",
    "benchmarks",
    "billing",
    "bit",
    "blog",
    "change-request",
    "change-requests",
    "changelog",
    "company",
    "compare",
    "dashboard",
    "device",
    "docs",
    "error",
    "explore",
    "forgot-password",
    "help",
    "inbox",
    "integrations",
    "issue",
    "issues",
    "llms.txt",
    "login",
    "logout",
    "lorx",
    "new",
    "notifications",
    "org",
    "orgs",
    "pricing",
    "privacy",
    "product",
    "profile",
    "projects",
    "register",
    "releases",
    "repo",
    "repo-new",
    "repos",
    "reset-password",
    "root",
    "run",
    "runners",
    "search",
    "security",
    "settings",
    "sign-in",
    "sign-up",
    "signin",
    "signout",
    "signup",
    "site",
    "status",
    "support",
    "system",
    "team",
    "teams",
    "terms",
    "user",
    "users",
    "workflows",
    "www",
];

/// A per-IP limit. These fail open when the limiter is saturated (see `auth::ratelimit`): the
/// per-login and per-address limits behind them still hold.
fn limit(state: &AppState, key: String, max: u32, window_secs: u64) -> Result<(), ApiError> {
    state
        .limits
        .hit_or_pass(&key, max, Duration::from_secs(window_secs))
        .map_err(ApiError::rate_limited)
}

/// Whether a silent throttle allows another email now (never an error: telling the caller
/// would reveal whether the address has an account). Fails closed: a saturated limiter sends
/// nothing rather than anything.
fn mail_allowed(state: &AppState, key: String, max: u32, window_secs: u64) -> bool {
    state
        .limits
        .hit(&key, max, Duration::from_secs(window_secs))
        .is_ok()
}

fn ip_key(ctx: &RequestContext) -> String {
    limit_key_for_ip(ctx.ip.as_deref())
}

/// `^[a-z0-9](?:[a-z0-9]|-(?=[a-z0-9])){0,38}$`, case-insensitive: 1 to 39 characters, letters,
/// digits and single hyphens between them.
pub(crate) fn username_error(u: &str) -> Option<&'static str> {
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

// ---- cookies ---------------------------------------------------------------------------------

fn nonce_cookie_name(state: &AppState) -> &'static str {
    if state.config.cookies_secure() {
        "__Host-lorx_signup"
    } else {
        "lorx_signup"
    }
}

/// The cookie binding this browser to its pending sign-up.
fn nonce_cookie(state: &AppState, nonce: String) -> Cookie<'static> {
    let mut c = Cookie::build((nonce_cookie_name(state), nonce))
        .http_only(true)
        .secure(state.config.cookies_secure())
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    c.set_max_age(cookie::time::Duration::hours(
        state.config.auth.signup_ttl_hours,
    ));
    c
}

fn clear_nonce_cookie(state: &AppState) -> Cookie<'static> {
    let mut c = Cookie::build((nonce_cookie_name(state), ""))
        .http_only(true)
        .secure(state.config.cookies_secure())
        .path("/")
        .build();
    c.make_removal();
    c
}

fn nonce_from(state: &AppState, jar: &CookieJar) -> Option<String> {
    jar.get(nonce_cookie_name(state))
        .map(|c| c.value().to_owned())
        .filter(|v| !v.is_empty())
}

/// Starts a session and returns the cookies that carry it: the session, and the known-device
/// marker for this account.
pub(crate) async fn start_session(
    state: &AppState,
    ctx: &RequestContext,
    user: &User,
    method: SignInMethod,
    remember: bool,
) -> ApiResult<[Cookie<'static>; 2]> {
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
    Ok([
        session_cookie(state, token, remember),
        device::cookie(state, user),
    ])
}

/// Sends mail without holding up the response, so its timing (and any provider failure) does
/// not show in the answer. Failures are logged.
fn send_later(state: &AppState, email: crate::mail::Email) {
    let mailer = state.mailer.clone();
    tokio::spawn(async move {
        if let Err(e) = mailer.send(email).await {
            tracing::error!(error = %e, "sending mail failed");
        }
    });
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
    /// `free`, or `pro`: Pro hasn't opened, so a `pro` sign-up gets a Free account and joins the
    /// Pro waitlist once verified. (`self` and `cloud`, from before, mean `free` and `pro`.)
    pub plan: String,
    pub accept_terms: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SignupAccepted {
    /// Always true: a 6-digit code is on its way, and it works in this browser only.
    pub pending_verification: bool,
    pub email: String,
}

/// Starts a sign-up: emails a 6-digit code that works in this browser. The account is created
/// when the code is confirmed. An address that already has an account gets the same answer (its
/// owner is emailed instead), so sign-up does not reveal which addresses are registered.
#[utoipa::path(
    post,
    path = "/auth/signup",
    tag = "auth",
    request_body = SignupRequest,
    responses(
        (status = 202, body = SignupAccepted),
        (status = 422, description = "A field is invalid, or the username belongs to an account", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<SignupRequest>,
) -> ApiResult<(StatusCode, CookieJar, Json<SignupAccepted>)> {
    if !state.config.auth.signup_open {
        return Err(ApiError::forbidden(
            "signup_closed",
            "This server creates accounts by invitation only.",
        ));
    }
    limit(&state, format!("signup:ip:{}", ip_key(&ctx)), 10, 3600)?;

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
    let plan = match req.plan.as_str() {
        "free" | "self" => "free",
        "pro" | "cloud" => "pro",
        _ => {
            fields.insert("plan".into(), "Choose Free or Pro.".into());
            "free"
        }
    };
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
    let email = req.email.trim().to_owned();
    // Usernames are public, so saying one belongs to an account reveals nothing. Pending
    // sign-ups reserve nothing: the first to verify gets the name.
    if state.store.username_exists(username).await? {
        return Err(ApiError::field("username", "That username is taken."));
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
    let nonce = random_token();
    let code = six_digit_code();
    let ttl = state.config.auth.code_ttl_secs;

    // Both branches write the same row, set the same cookie and give the same answer. For an
    // address that already has an account the row can never complete, and its code is never
    // mailed: the owner is told someone tried instead. Everything verify and resend do with it
    // (counting guesses, expiring, cooldowns) is identical, so neither reveals the difference.
    let existing = state
        .store
        .user_by_email(&email)
        .await?
        .map(|(owner, _)| owner);
    let pending = state
        .store
        .create_pending_signup(NewPendingSignup {
            email: &email,
            username,
            name,
            kind: &req.kind,
            team_name,
            plan,
            password_hash: &hash,
            nonce_hash: &sha256_hex(&nonce),
            code_hash: &sha256_hex(&code),
            existing_user_id: existing.as_ref().map(|o| o.id.as_str()),
            code_ttl: ChronoDuration::seconds(ttl),
            lifetime: ChronoDuration::hours(state.config.auth.signup_ttl_hours),
        })
        .await?;
    let sent = mail_pending(&state, &MailBudget::new(&ctx, &email), &pending, &code);
    match &existing {
        Some(owner) => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.signup_existing_email",
                Some(&owner.id),
                json!({ "pending": pending.id, "notified": sent }),
            )
            .await?
        }
        None => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.signup",
                None,
                json!({ "pending": pending.id, "kind": req.kind, "plan": plan, "sent": sent }),
            )
            .await?
        }
    }
    Ok((
        StatusCode::ACCEPTED,
        jar.add(nonce_cookie(&state, nonce)),
        Json(SignupAccepted {
            pending_verification: true,
            email,
        }),
    ))
}

/// The per-address mail budget for sign-ups, shared by every pending sign-up for the address
/// whether or not it already has an account (so the budget itself reveals nothing).
struct MailBudget {
    per_source: String,
    overall: String,
}

impl MailBudget {
    fn new(ctx: &RequestContext, email: &str) -> Self {
        let address = lorx_db::normalise_key(email);
        Self {
            per_source: format!("mail:addrsrc:{address}:{}", ip_key(ctx)),
            overall: format!("mail:addr:{address}"),
        }
    }

    /// Whether a mail may go out, without spending any budget.
    fn available(&self, state: &AppState) -> bool {
        state
            .limits
            .check(&self.per_source, MAILS_PER_ADDRESS_PER_SOURCE)
            .is_ok()
            && state.limits.check(&self.overall, MAILS_PER_ADDRESS).is_ok()
    }

    /// Spends one mail. False if the budget ran out meanwhile (or the limiter is saturated).
    fn spend(&self, state: &AppState) -> bool {
        let hour = Duration::from_secs(3600);
        state
            .limits
            .hit(&self.per_source, MAILS_PER_ADDRESS_PER_SOURCE, hour)
            .is_ok()
            && state
                .limits
                .hit(&self.overall, MAILS_PER_ADDRESS, hour)
                .is_ok()
    }
}

/// Mails what a pending sign-up's address should get, if the address's budget allows: the
/// code, or, when the address already has an account, a notice to its owner (itself at most
/// once an hour). Both spend the budget the same way. Returns whether the budget was spent.
fn mail_pending(
    state: &AppState,
    budget: &MailBudget,
    pending: &PendingSignup,
    code: &str,
) -> bool {
    if !budget.spend(state) {
        return false;
    }
    match &pending.existing_user_id {
        Some(owner) => {
            if mail_allowed(state, format!("mail:exists:{owner}"), 1, 3600) {
                send_later(
                    state,
                    templates::account_exists(&pending.email, &state.config.web_base()),
                );
            }
        }
        None => send_later(
            state,
            templates::signup_code(
                &pending.email,
                &pending.name,
                code,
                state.config.auth.code_ttl_secs / 60,
                &state.config.web_base(),
            ),
        ),
    }
    true
}

// ---- verify email ----------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    pub email: String,
    #[schema(example = "482913")]
    pub code: String,
}

/// Confirms the emailed code, creates the account and signs it in. Works only in the browser
/// that started the sign-up.
#[utoipa::path(
    post,
    path = "/auth/verify-email",
    tag = "auth",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "The account is created and signed in; the session cookie is set", body = Me),
        (status = 400, description = "`invalid_code`, or `code_expired` after too many wrong tries (ask for a new one)", body = ErrorBody),
        (status = 409, description = "`username_taken` or `email_taken`: someone else verified first", body = ErrorBody),
        (status = 503, description = "`account_created`: the account exists but the session could not start; sign in", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<VerifyEmailRequest>,
) -> ApiResult<Response> {
    limit(&state, format!("verify:ip:{}", ip_key(&ctx)), 30, 600)?;
    let invalid = || {
        ApiError::bad_request(
            "invalid_code",
            "That code isn't right, or it has expired. Ask for a new one.",
        )
    };

    let pending = match nonce_from(&state, &jar) {
        Some(nonce) => {
            state
                .store
                .pending_signup_by_nonce(&sha256_hex(&nonce))
                .await?
        }
        None => None,
    };
    let Some(pending) =
        pending.filter(|p| lorx_db::normalise_key(&p.email) == lorx_db::normalise_key(&req.email))
    else {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            None,
            json!({ "reason": "no_pending_signup" }),
        )
        .await?;
        return Err(invalid());
    };
    // Count the guess before checking it, atomically, so parallel guesses cannot exceed the cap.
    if !state
        .store
        .count_pending_attempt(&pending.id, state.config.auth.code_max_attempts)
        .await?
    {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            None,
            json!({ "reason": "attempts_exhausted", "pending": pending.id }),
        )
        .await?;
        return Err(ApiError::bad_request(
            "code_expired",
            "Too many wrong tries. Ask for a new code.",
        ));
    }
    // A sign-up for an address that already had an account never completes; its code was never
    // sent, and it answers exactly like a wrong guess.
    if !constant_time_eq(&sha256_hex(req.code.trim()), &pending.code_hash)
        || pending.existing_user_id.is_some()
    {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.verify_failed",
            None,
            json!({ "reason": "wrong_code", "pending": pending.id }),
        )
        .await?;
        return Err(invalid());
    }
    let user = match state.store.complete_pending_signup(&pending.id).await {
        Ok((user, _)) => user,
        Err(DbError::UsernameTaken) => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.verify_failed",
                None,
                json!({ "reason": "username_taken", "pending": pending.id }),
            )
            .await?;
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "username_taken",
                "Someone took that username while you were verifying. Sign up again with another one.",
            ));
        }
        Err(DbError::EmailTaken) => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.verify_failed",
                None,
                json!({ "reason": "email_taken", "pending": pending.id }),
            )
            .await?;
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "email_taken",
                "This address now has an account. Sign in instead.",
            ));
        }
        Err(DbError::PendingGone) => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.verify_failed",
                None,
                json!({ "reason": "already_used", "pending": pending.id }),
            )
            .await?;
            return Err(invalid());
        }
        Err(e) => return Err(e.into()),
    };
    // The account now exists (and a Pro sign-up is on the Pro waitlist). If starting the session
    // fails, say so plainly: the code is used up, and the way on is to sign in.
    let [session, known] = start_session(&state, &ctx, &user, SignInMethod::EmailCode, false).await.map_err(|e| {
        tracing::error!(error = ?e, user = %user.id, "account created but the session could not start");
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "account_created", "Your account is ready, but we couldn't sign you in. Sign in to continue.")
    })?;
    // From here on the browser is signed in, so every answer carries the session cookies: a
    // failure below must not strand a signed-in session the browser never received.
    let jar = jar.add(session).add(known).add(clear_nonce_cookie(&state));
    let rest = async {
        audit::record(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "auth.email_verified",
            Some(&user.id),
            json!({ "pending": pending.id }),
        )
        .await?;
        me_for(&state, &user.id).await
    }
    .await;
    Ok(match rest {
        Ok(me) => (jar, Json(me)).into_response(),
        Err(e) => {
            tracing::error!(user = %user.id, "signed in after verification, but finishing the answer failed");
            (jar, e).into_response()
        }
    })
}

#[derive(Deserialize, ToSchema)]
pub struct EmailRequest {
    pub email: String,
}

/// Emails a new code for this browser's pending sign-up (at most one every 30 seconds, and a
/// few in total). Always answers 202; the code already in the inbox keeps working until the new
/// one is sent.
#[utoipa::path(post, path = "/auth/resend-code", tag = "auth", responses((status = 202), (status = 429, body = ErrorBody)))]
pub async fn resend_code(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
) -> ApiResult<StatusCode> {
    limit(&state, format!("resend:ip:{}", ip_key(&ctx)), 10, 3600)?;
    let pending = match nonce_from(&state, &jar) {
        Some(nonce) => {
            state
                .store
                .pending_signup_by_nonce(&sha256_hex(&nonce))
                .await?
        }
        None => None,
    };
    let mut sent = false;
    if let Some(p) = &pending {
        // Replace the code only if the new one can go out: a resend that sends nothing must
        // leave the code already in the inbox working.
        let budget = MailBudget::new(&ctx, &p.email);
        if budget.available(&state) {
            let a = &state.config.auth;
            let code = six_digit_code();
            let reissued = state
                .store
                .reissue_pending_code(
                    &p.id,
                    &sha256_hex(&code),
                    ChronoDuration::seconds(a.code_ttl_secs),
                    ChronoDuration::seconds(a.resend_cooldown_secs),
                    a.max_code_sends,
                )
                .await?;
            sent = reissued && mail_pending(&state, &budget, p, &code);
        }
    }
    let details = json!({ "pending": pending.as_ref().map(|p| p.id.clone()), "sent": sent });
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.code_resent",
        None,
        details,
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
        (status = 429, description = "Too many attempts from this address, or on this account from browsers it has not signed in on", body = ErrorBody),
    )
)]
pub async fn signin(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<SigninRequest>,
) -> ApiResult<Response> {
    limit(&state, format!("signin:ip:{}", ip_key(&ctx)), 30, 300)?;
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "That username or password isn't right.",
        )
    };

    let user = state.store.user_by_login(&req.username_or_email).await?;
    // The lockout belongs to the login name as typed (normalised), counted before the password
    // is checked so a parallel burst cannot exceed it. Keying on the account instead would let
    // anyone test whether an email and a username share an account (exhaust one, try the
    // other). An account with n names therefore allows n × 10 guesses per window. Browsers that
    // have signed in to the account before are exempt, so an attacker cannot lock the owner out
    // of them. A saturated limiter refuses rather than switch the lockout off.
    let known = user
        .as_ref()
        .is_some_and(|u| device::is_known(&state, &jar, u));
    if !known {
        let key = format!(
            "signin:login:{}",
            lorx_db::normalise_key(&req.username_or_email)
        );
        state
            .limits
            .hit(&key, LOGIN_ATTEMPTS, LOGIN_WINDOW)
            .map_err(ApiError::rate_limited)?;
    }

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
    let subject = user.as_ref().map(|u| u.id.clone());
    let Some(user) = user.filter(|u| ok && u.disabled_at.is_none()) else {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.signin_failed",
            subject.as_deref(),
            json!({ "known_device": known }),
        )
        .await?;
        return Err(invalid());
    };
    let [session, device_cookie] =
        start_session(&state, &ctx, &user, SignInMethod::Password, req.remember).await?;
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
    Ok((jar.add(session).add(device_cookie), Json(me)).into_response())
}

/// Ends the current session.
#[utoipa::path(post, path = "/auth/signout", tag = "auth", responses((status = 204)))]
pub async fn signout(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    match current {
        Some(c) => {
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
        None => {
            audit::record(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.signout",
                None,
                json!({ "session": null }),
            )
            .await?;
        }
    }
    Ok((
        jar.add(clear_session_cookie(&state)),
        StatusCode::NO_CONTENT,
    ))
}

// ---- password reset --------------------------------------------------------------------------

/// Emails a single-use reset link if the address has an account. Always answers 202, in the same
/// time either way (the email is sent in the background). At most one email per account per
/// minute; asking again sooner quietly sends nothing, so nobody can block a reset.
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
    limit(&state, format!("forgot:ip:{}", ip_key(&ctx)), 10, 3600)?;
    let target = state.store.user_by_email(&req.email).await?;
    let mut sent = false;
    if let Some((user, addr)) = &target
        && user.disabled_at.is_none()
        && mail_allowed(&state, format!("mail:forgot:{}", user.id), 1, 60)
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
        // After `#`: browsers never send the fragment to a server, so the token reaches no log.
        let link = format!("{}/reset-password#token={token}", state.config.web_base());
        send_later(
            &state,
            templates::password_reset(&addr.address, &link, ttl / 60, &state.config.web_base()),
        );
        sent = true;
    }
    let subject = target.as_ref().map(|(u, _)| u.id.as_str());
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.password_reset_requested",
        subject,
        json!({ "sent": sent }),
    )
    .await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
pub struct ResetRequest {
    pub token: String,
    pub password: String,
}

/// Sets a new password with a reset link's token. The link works once; every other reset link,
/// every session and every known-device cookie of the account stops working, and this browser
/// becomes the account's one known device (so the owner cannot be locked out of it).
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
    jar: CookieJar,
    Json(req): Json<ResetRequest>,
) -> ApiResult<(CookieJar, StatusCode)> {
    limit(&state, format!("reset:ip:{}", ip_key(&ctx)), 20, 3600)?;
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
            json!({ "reason": "invalid_token" }),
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
    let rejected = match password::policy_error(&req.password, &user.username, address) {
        Some(m) => Some(m),
        None if state.config.auth.breach_check
            && password::is_breached(&state.http, &req.password).await =>
        {
            Some("This password appears in known data breaches. Choose a different one.")
        }
        None => None,
    };
    if let Some(m) = rejected {
        audit::record(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.password_reset_failed",
            Some(&user.id),
            json!({ "reason": "password_rejected" }),
        )
        .await?;
        return Err(ApiError::field("password", m));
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
    let stamp = state.store.rotate_security_stamp(&user.id).await?;
    let retired = state.store.retire_password_resets(&user.id).await?;
    let revoked = state.store.revoke_sessions(&user.id, None).await?;
    if let Some(p) = &primary {
        let now = chrono::Utc::now();
        let tokens: Vec<String> = state
            .store
            .tokens_of(&user.id)
            .await?
            .into_iter()
            .filter(|t| t.live_at(now))
            .map(|t| format!("{} (lorx_pat_…{})", t.name, t.last4))
            .collect();
        send_later(
            &state,
            templates::password_changed(&p.address, &state.config.web_base(), &tokens),
        );
    }
    audit::record(
        &state,
        &ctx,
        Actor::Anonymous,
        "auth.password_reset",
        Some(&user.id),
        json!({ "sessions_revoked": revoked, "other_links_retired": retired }),
    )
    .await?;
    let user = User {
        security_stamp: stamp,
        ..user
    };
    Ok((
        jar.add(device::cookie(&state, &user)),
        StatusCode::NO_CONTENT,
    ))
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

    /// Every first path segment of the web app (`apps/site/src/app`, route groups skipped) is a
    /// reserved name: an account called `projects` would have a profile nobody could reach.
    #[test]
    fn reserved_names_cover_the_web_app_routes() {
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/site/src/app");
        if !app.is_dir() {
            return; // Built outside the monorepo.
        }
        fn first_segments(dir: &std::path::Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !entry.path().is_dir() || name.starts_with('[') || name.starts_with('_') {
                    continue;
                }
                if name.starts_with('(') {
                    first_segments(&entry.path(), out);
                } else {
                    out.push(name);
                }
            }
        }
        let mut routes = Vec::new();
        first_segments(&app, &mut routes);
        assert!(!routes.is_empty());
        let missing: Vec<&String> = routes
            .iter()
            .filter(|r| !RESERVED.contains(&r.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "web routes that are not reserved usernames: {missing:?}"
        );
    }
}
