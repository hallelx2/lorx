//! Sign in with Google: OpenID Connect authorization code flow with PKCE, state and nonce.
//!
//! `GET /auth/google/start` sends the browser to Google with a random `state`, a PKCE
//! challenge and an OIDC `nonce`; `GET /auth/google/callback` comes back with a code. Each
//! flow is stored under the hash of its state, bound to the browser that started it (a cookie
//! nonce), and used once. The ID token is checked against Google's JWKS: signature, issuer,
//! audience, expiry and nonce. A verified email is required.
//!
//! What the callback does matches GitHub (HAL-1479):
//! - **Sign in.** A Google user already linked to an account signs in. A new one confirms a
//!   username. If that email already belongs to an account, nothing is linked.
//! - **Link.** Adds Google to the signed-in account.
//! - **Step-up.** For accounts without a password: proving it's you through Google.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::Engine as _;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use lorx_core::{Actor, SignInMethod, User};
use lorx_db::{Error as DbError, FlowIntent, NewOAuthFlow, OAuthFlow, ProviderProfile};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Digest;
use utoipa::{IntoParams, ToSchema};

use crate::{
    api::{
        auth::{start_session, username_error},
        me::{Me, me_for},
    },
    audit,
    auth::{
        context::{RequestContext, limit_key_for_ip},
        session::CookieSession,
        step_up,
        tokens::{random_token, sha256_hex},
    },
    config::GoogleConfig,
    error::{ApiError, ApiResult, ErrorBody},
    mail::templates,
    state::AppState,
};

const PROVIDER: &str = "google";
const FLOW_TTL_SECS: i64 = 600;
const CONFIRM_TTL_SECS: i64 = 1800;
const JWKS_TTL: Duration = Duration::from_secs(3600);

fn browser_cookie_name(state: &AppState) -> &'static str {
    if state.config.cookies_secure() {
        "__Host-lorx_oauth"
    } else {
        "lorx_oauth"
    }
}

fn browser_cookie(state: &AppState, nonce: String) -> Cookie<'static> {
    let mut c = Cookie::build((browser_cookie_name(state), nonce))
        .http_only(true)
        .secure(state.config.cookies_secure())
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    c.set_max_age(cookie::time::Duration::seconds(CONFIRM_TTL_SECS));
    c
}

fn browser_nonce(state: &AppState, jar: &CookieJar) -> Option<String> {
    jar.get(browser_cookie_name(state))
        .map(|c| c.value().to_owned())
        .filter(|v| !v.is_empty())
}

fn google(state: &AppState) -> ApiResult<&GoogleConfig> {
    state
        .config
        .google
        .as_ref()
        .ok_or_else(|| ApiError::not_found("Sign in with Google is not set up on this server."))
}

fn safe_return(to: Option<&str>) -> String {
    match to {
        Some(p)
            if p.starts_with('/')
                && !p.starts_with("//")
                && !p.contains('\\')
                && !p.chars().any(char::is_control) =>
        {
            p.to_owned()
        }
        _ => "/dashboard".into(),
    }
}

fn web_url(state: &AppState, path: &str, params: &[(&str, &str)]) -> String {
    let base = state.config.web_base();
    match reqwest::Url::parse(&format!("{base}{path}")) {
        Ok(mut url) => {
            {
                let mut q = url.query_pairs_mut();
                for (k, v) in params {
                    q.append_pair(k, v);
                }
            }
            url.to_string()
        }
        Err(_) => format!("{base}/register"),
    }
}

fn to_web(state: &AppState, path: &str, params: &[(&str, &str)]) -> Response {
    Redirect::to(&web_url(state, path, params)).into_response()
}

const SIGN_IN_PAGE: &str = "/register#signin";

#[derive(Deserialize, IntoParams)]
pub struct GoogleStartQuery {
    /// `signin` (default), `link` (add Google to your account) or `step_up`.
    pub intent: Option<String>,
    /// A path in the web app to come back to.
    pub return_to: Option<String>,
    /// For `intent=link`: a step-up id from `POST /auth/step-up`.
    pub step_up: Option<String>,
}

/// Starts signing in (or linking, or stepping up) with Google: redirects to Google.
#[utoipa::path(
    get,
    path = "/auth/google/start",
    tag = "auth",
    operation_id = "google_start",
    params(GoogleStartQuery),
    responses((status = 302, description = "To Google"), (status = 401, body = ErrorBody), (status = 404, description = "Not set up", body = ErrorBody))
)]
pub async fn start(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<GoogleStartQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let g = google(&state)?;
    state
        .limits
        .hit_or_pass(
            &format!("google:start:{}", limit_key_for_ip(ctx.ip.as_deref())),
            30,
            std::time::Duration::from_secs(600),
        )
        .map_err(ApiError::rate_limited)?;
    let intent = match q.intent.as_deref() {
        None | Some("signin") => FlowIntent::SignIn,
        Some("link") => FlowIntent::Link,
        Some("step_up") => FlowIntent::StepUp,
        Some(_) => return Err(ApiError::field("intent", "Use signin, link or step_up.")),
    };
    if intent != FlowIntent::SignIn {
        let Some(c) = &current else {
            return Err(ApiError::unauthenticated());
        };
        match intent {
            FlowIntent::Link => {
                let mut headers = HeaderMap::new();
                if let Some(id) = q.step_up.as_deref().and_then(|v| v.parse().ok()) {
                    headers.insert(step_up::HEADER, id);
                }
                step_up::require_session(&state, &c.session, &headers).await?;
            }
            FlowIntent::StepUp if state.store.password_hash(&c.user.id).await?.is_some() => {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "use_password",
                    "Confirm with your password instead.",
                ));
            }
            _ => {}
        }
    }
    let state_token = random_token();
    let verifier = random_token();
    let oidc_nonce = random_token();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(verifier.as_bytes()));
    let nonce = browser_nonce(&state, &jar).unwrap_or_else(random_token);
    state
        .store
        .create_oauth_flow(NewOAuthFlow {
            provider: PROVIDER,
            state_hash: &sha256_hex(&state_token),
            browser_hash: &sha256_hex(&nonce),
            intent,
            user_id: current.as_ref().map(|c| c.user.id.as_str()),
            session_id: current.as_ref().map(|c| c.session.id.as_str()),
            return_to: &safe_return(q.return_to.as_deref()),
            code_verifier: &verifier,
            oidc_nonce: Some(&oidc_nonce),
            ttl: chrono::Duration::seconds(FLOW_TTL_SECS),
        })
        .await?;
    // The browser starts on the web origin (lorx.space proxies /api/v1). `__Host-` cookies
    // set there are not sent to public_url when that is a different host, so the callback
    // must land on the same origin as the start.
    let redirect_uri = format!("{}/api/v1/auth/google/callback", state.config.web_base());
    let mut url = reqwest::Url::parse(&format!(
        "{}/o/oauth2/v2/auth",
        g.oauth_base.trim_end_matches('/')
    ))
    .map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("client_id", &g.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("state", &state_token)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("nonce", &oidc_nonce)
        .append_pair("access_type", "online")
        .append_pair("prompt", "select_account");
    let actor = current.as_ref().map_or(Actor::Anonymous, |c| Actor::User {
        id: c.user.id.clone(),
    });
    audit::record_after(
        &state,
        &ctx,
        actor,
        "auth.google_start",
        current.as_ref().map(|c| c.user.id.as_str()),
        json!({ "intent": intent.as_str() }),
    )
    .await;
    Ok((
        jar.add(browser_cookie(&state, nonce)),
        Redirect::to(url.as_str()).into_response(),
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct GoogleCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    /// Set by Google when the person declined.
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdClaims {
    iss: String,
    aud: Audience,
    exp: i64,
    sub: String,
    nonce: Option<String>,
    email: Option<String>,
    email_verified: Option<Value>,
    name: Option<String>,
    azp: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, client_id: &str) -> bool {
        match self {
            Audience::One(a) => a == client_id,
            Audience::Many(list) => list.iter().any(|a| a == client_id),
        }
    }
}

#[derive(Debug, Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwk {
    kid: Option<String>,
    kty: String,
    n: Option<String>,
    e: Option<String>,
    alg: Option<String>,
}

type JwksCache = Mutex<HashMap<String, (Instant, Vec<Jwk>)>>;

fn jwks_cache() -> &'static JwksCache {
    static CACHE: OnceLock<JwksCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn jwks(state: &AppState, g: &GoogleConfig, refresh: bool) -> Result<Vec<Jwk>, &'static str> {
    if !refresh {
        let cache = jwks_cache().lock().expect("jwks cache");
        if let Some((at, keys)) = cache.get(&g.jwks_url)
            && at.elapsed() < JWKS_TTL
        {
            return Ok(keys.clone());
        }
    }
    let set: JwkSet = state
        .http
        .get(&g.jwks_url)
        .send()
        .await
        .map_err(|_| "google_unreachable")?
        .json()
        .await
        .map_err(|_| "google_failed")?;
    let keys = set.keys;
    jwks_cache()
        .lock()
        .expect("jwks cache")
        .insert(g.jwks_url.clone(), (Instant::now(), keys.clone()));
    Ok(keys)
}

fn issuer_ok(configured: &str, got: &str) -> bool {
    if got == configured {
        return true;
    }
    // Google documents both forms.
    configured == "https://accounts.google.com" && got == "accounts.google.com"
}

fn email_verified(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => s == "true",
        _ => false,
    }
}

/// Exchanges the code (with the PKCE verifier) and validates the ID token.
async fn fetch_profile(
    state: &AppState,
    g: &GoogleConfig,
    code: &str,
    verifier: &str,
    expected_nonce: &str,
) -> Result<ProviderProfile, &'static str> {
    let redirect_uri = format!("{}/api/v1/auth/google/callback", state.config.web_base());
    let token: Value = state
        .http
        .post(&g.token_url)
        .form(&[
            ("client_id", g.client_id.as_str()),
            ("client_secret", g.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|_| "google_unreachable")?
        .json()
        .await
        .map_err(|_| "google_failed")?;
    let id_token = token["id_token"].as_str().ok_or("google_failed")?;
    let header = decode_header(id_token).map_err(|_| "google_failed")?;
    if header.alg != Algorithm::RS256 {
        return Err("google_failed");
    }
    let find_key = |keys: &[Jwk]| {
        keys.iter()
            .find(|k| {
                k.kty == "RSA"
                    && k.n.is_some()
                    && k.e.is_some()
                    && header
                        .kid
                        .as_ref()
                        .is_none_or(|kid| k.kid.as_ref() == Some(kid))
                    && k.alg.as_deref().is_none_or(|a| a == "RS256")
            })
            .cloned()
    };
    let keys = jwks(state, g, false).await?;
    let jwk = match find_key(&keys) {
        Some(jwk) => jwk,
        // Google may have rotated to a key that is not in a still-fresh cache.
        None => find_key(&jwks(state, g, true).await?).ok_or("google_failed")?,
    };
    let key =
        DecodingKey::from_rsa_components(jwk.n.as_deref().unwrap(), jwk.e.as_deref().unwrap())
            .map_err(|_| "google_failed")?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[&g.client_id]);
    validation.set_issuer(&[
        &g.issuer,
        "accounts.google.com",
        "https://accounts.google.com",
    ]);
    validation.leeway = 60;
    let claims = decode::<IdClaims>(id_token, &key, &validation)
        .map_err(|_| "google_failed")?
        .claims;
    if !issuer_ok(&g.issuer, &claims.iss) {
        return Err("google_failed");
    }
    if !claims.aud.contains(&g.client_id) {
        return Err("google_failed");
    }
    if claims.exp < chrono::Utc::now().timestamp() - 60 {
        return Err("google_failed");
    }
    if let Some(azp) = claims.azp.as_deref()
        && azp != g.client_id
    {
        return Err("google_failed");
    }
    match claims.nonce.as_deref() {
        Some(n) if n == expected_nonce => {}
        _ => return Err("google_failed"),
    }
    if claims.sub.is_empty() || claims.sub.len() > 255 {
        return Err("google_failed");
    }
    let verified = claims.email_verified.as_ref().is_some_and(email_verified);
    let email = claims
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_owned);
    let verified_email = if verified { email.clone() } else { None };
    let login = email
        .clone()
        .unwrap_or_else(|| claims.sub.clone())
        .chars()
        .take(100)
        .collect::<String>();
    let name = claims
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&login)
        .to_owned();
    Ok(ProviderProfile {
        provider_user_id: claims.sub,
        login,
        name,
        verified_email,
    })
}

/// Where Google sends the browser back.
#[utoipa::path(
    get,
    path = "/auth/google/callback",
    tag = "auth",
    operation_id = "google_callback",
    params(GoogleCallbackQuery),
    responses((status = 303, description = "Into the web app, with `?error=` on failure"))
)]
pub async fn callback(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<GoogleCallbackQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let g = google(&state)?;
    let fail = |page: String, user: Option<String>, reason: &'static str| {
        let state = state.clone();
        let ctx = ctx.clone();
        async move {
            let actor = user
                .clone()
                .map_or(Actor::Anonymous, |id| Actor::User { id });
            audit::record_after(
                &state,
                &ctx,
                actor,
                "auth.google_failed",
                user.as_deref(),
                json!({ "reason": reason }),
            )
            .await;
            to_web(&state, &page, &[("error", reason)])
        }
    };
    let (Some(state_token), Some(nonce)) = (q.state.as_deref(), browser_nonce(&state, &jar)) else {
        return Ok((jar, fail(SIGN_IN_PAGE.into(), None, "google_state").await));
    };
    let Some(flow) = state
        .store
        .claim_oauth_flow(PROVIDER, &sha256_hex(state_token), &sha256_hex(&nonce))
        .await?
    else {
        return Ok((jar, fail(SIGN_IN_PAGE.into(), None, "google_state").await));
    };
    let page = if flow.intent == FlowIntent::SignIn {
        SIGN_IN_PAGE.to_owned()
    } else {
        flow.return_to.clone()
    };
    if flow.intent != FlowIntent::SignIn {
        let still_here = match (&current, &flow.session_id, &flow.user_id) {
            (Some(c), Some(sid), Some(uid)) => {
                c.session.id == *sid && c.user.id == *uid && c.user.disabled_at.is_none()
            }
            _ => false,
        };
        if !still_here {
            return Ok((
                jar,
                fail(page, flow.user_id.clone(), "google_session_changed").await,
            ));
        }
    }
    if q.error.is_some() {
        return Ok((jar, fail(page, flow.user_id.clone(), "google_denied").await));
    }
    let Some(code) = q.code.as_deref() else {
        return Ok((jar, fail(page, flow.user_id.clone(), "google_failed").await));
    };
    let Some(expected_nonce) = flow.oidc_nonce.as_deref() else {
        return Ok((jar, fail(page, flow.user_id.clone(), "google_failed").await));
    };
    let profile = match fetch_profile(&state, g, code, &flow.code_verifier, expected_nonce).await {
        Ok(p) => p,
        Err(why) => return Ok((jar, fail(page, flow.user_id.clone(), why).await)),
    };
    let linked = state
        .store
        .identity_by_provider_user(PROVIDER, &profile.provider_user_id)
        .await?;
    match flow.intent {
        FlowIntent::SignIn => sign_in(&state, &ctx, jar, &flow, profile, linked).await,
        FlowIntent::Link => {
            let user_id = flow.user_id.clone().unwrap_or_default();
            let live = match &flow.session_id {
                Some(sid) => state
                    .store
                    .live_session(sid)
                    .await?
                    .is_some_and(|s| s.user_id == user_id),
                None => false,
            };
            if !live {
                return Ok((
                    jar,
                    fail(page, Some(user_id), "google_session_changed").await,
                ));
            }
            match &linked {
                Some(i) if i.user_id == user_id => {}
                Some(_) => {
                    return Ok((
                        jar,
                        fail(page, Some(user_id), "google_linked_elsewhere").await,
                    ));
                }
                None => match state
                    .store
                    .link_identity(&user_id, PROVIDER, &profile)
                    .await
                {
                    Ok(_) => {}
                    Err(DbError::IdentityTaken) => {
                        return Ok((
                            jar,
                            fail(page, Some(user_id), "google_linked_elsewhere").await,
                        ));
                    }
                    Err(e) => return Err(e.into()),
                },
            }
            audit::record_after(
                &state,
                &ctx,
                Actor::User {
                    id: user_id.clone(),
                },
                "identity.link",
                Some(&user_id),
                json!({ "provider": PROVIDER, "login": profile.login }),
            )
            .await;
            if let Some(primary) = state
                .store
                .emails_of(&user_id)
                .await?
                .into_iter()
                .find(|e| e.primary)
            {
                let mailer = state.mailer.clone();
                let mail = templates::identity_linked(
                    &primary.address,
                    "Google",
                    &profile.login,
                    &state.config.web_base(),
                );
                tokio::spawn(async move {
                    if let Err(e) = mailer.send(mail).await {
                        tracing::error!(error = %e, "sending mail failed");
                    }
                });
            }
            Ok((
                jar,
                to_web(&state, &flow.return_to, &[("linked", PROVIDER)]),
            ))
        }
        // Only the GitHub App's own callback handles installs.
        FlowIntent::Install => Ok((jar, fail(page, flow.user_id.clone(), "google_state").await)),
        FlowIntent::StepUp => {
            let user_id = flow.user_id.clone().unwrap_or_default();
            let still_linked = state
                .store
                .identity_by_provider_user(PROVIDER, &profile.provider_user_id)
                .await?;
            let (Some(identity), Some(session_id)) = (
                still_linked.filter(|i| i.user_id == user_id),
                flow.session_id.clone(),
            ) else {
                return Ok((jar, fail(page, Some(user_id), "google_mismatch").await));
            };
            state
                .store
                .touch_identity(&identity.id, &profile.login)
                .await?;
            let ttl = chrono::Duration::seconds(state.config.auth.step_up_ttl_secs);
            let (step_up_id, _) = state.store.create_step_up(&session_id, ttl).await?;
            audit::record_after(
                &state,
                &ctx,
                Actor::User {
                    id: user_id.clone(),
                },
                "auth.step_up",
                Some(&user_id),
                json!({ "via": PROVIDER }),
            )
            .await;
            Ok((
                jar,
                to_web(&state, &flow.return_to, &[("step_up", &step_up_id)]),
            ))
        }
    }
}

async fn sign_in(
    state: &AppState,
    ctx: &RequestContext,
    jar: CookieJar,
    flow: &OAuthFlow,
    profile: ProviderProfile,
    linked: Option<lorx_db::Identity>,
) -> ApiResult<(CookieJar, Response)> {
    let failed = |reason: &'static str| async move {
        audit::record_after(
            state,
            ctx,
            Actor::Anonymous,
            "auth.google_failed",
            None,
            json!({ "reason": reason }),
        )
        .await;
        to_web(state, SIGN_IN_PAGE, &[("error", reason)])
    };
    if let Some(identity) = linked {
        // Unlink may have committed after the first lookup. Sign in only if the row is still there.
        let Some(identity) = state
            .store
            .identity_by_provider_user(PROVIDER, &profile.provider_user_id)
            .await?
            .filter(|i| i.id == identity.id)
        else {
            return Ok((jar, failed("google_failed").await));
        };
        let user = state
            .store
            .user_by_id(&identity.user_id)
            .await?
            .filter(|u| u.disabled_at.is_none());
        let Some(user) = user else {
            return Ok((jar, failed("account_disabled").await));
        };
        state
            .store
            .touch_identity(&identity.id, &profile.login)
            .await?;
        let [session, known] = start_session(state, ctx, &user, SignInMethod::Google, true).await?;
        audit::record_after(
            state,
            ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "auth.signin",
            Some(&user.id),
            json!({ "method": PROVIDER }),
        )
        .await;
        return Ok((
            jar.add(session).add(known),
            to_web(state, &flow.return_to, &[]),
        ));
    }
    let Some(email) = profile.verified_email.clone() else {
        return Ok((jar, failed("google_no_verified_email").await));
    };
    if state.store.user_by_email(&email).await?.is_some() {
        return Ok((jar, failed("google_email_exists").await));
    }
    if !state.config.auth.signup_open {
        return Ok((jar, failed("signup_closed").await));
    }
    let token = random_token();
    state
        .store
        .hold_profile(
            &flow.id,
            &profile,
            &sha256_hex(&token),
            chrono::Duration::seconds(CONFIRM_TTL_SECS),
        )
        .await?;
    // The completion token lasts 30 minutes from now. Refresh the browser nonce so it does too.
    let jar = match browser_nonce(state, &jar) {
        Some(nonce) => jar.add(browser_cookie(state, nonce)),
        None => jar,
    };
    let suggested = suggest_username(state, &profile.login).await?;
    audit::record_after(
        state,
        ctx,
        Actor::Anonymous,
        "auth.google_new",
        None,
        json!({ "login": profile.login }),
    )
    .await;
    let page = format!(
        "/register{}#create",
        if flow.return_to == "/dashboard" {
            String::new()
        } else {
            format!("?return={}", urlencode(&flow.return_to))
        }
    );
    Ok((
        jar,
        to_web(
            state,
            &page,
            &[
                ("google_token", &token),
                ("username", &suggested),
                ("name", &profile.name),
            ],
        ),
    ))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A username from the email's local part if it is valid and free, else a free variant.
async fn suggest_username(state: &AppState, login: &str) -> ApiResult<String> {
    let local = login.split('@').next().unwrap_or(login);
    let base: String = local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(36)
        .collect();
    let base = base.trim_matches('-').to_ascii_lowercase();
    let base = if username_error(&base).is_none() {
        base
    } else {
        "user".to_owned()
    };
    for n in 0..20 {
        let candidate = if n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        if username_error(&candidate).is_none() && !state.store.username_exists(&candidate).await? {
            return Ok(candidate);
        }
    }
    Ok(format!(
        "{base}-{}",
        random_token()[..6]
            .to_ascii_lowercase()
            .replace(['-', '_'], "x")
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct GoogleCompleteRequest {
    /// The `google_token` from the redirect to `/register`.
    pub token: String,
    pub username: String,
    /// Your name; Google's by default.
    pub name: Option<String>,
}

/// Finishes signing up with Google: creates the account with the chosen username and signs
/// in. Works once, from the browser that started it, within 30 minutes.
#[utoipa::path(
    post,
    path = "/auth/google/complete",
    tag = "auth",
    operation_id = "google_complete",
    request_body = GoogleCompleteRequest,
    responses(
        (status = 200, body = Me),
        (status = 400, description = "`invalid_token`: expired, used, or another browser", body = ErrorBody),
        (status = 409, description = "`email_taken` or `google_linked_elsewhere`: something changed meanwhile", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn complete(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<GoogleCompleteRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    google(&state)?;
    let invalid = || {
        ApiError::bad_request(
            "invalid_token",
            "This sign-up link has expired. Continue with Google again.",
        )
    };
    let nonce = browser_nonce(&state, &jar).ok_or_else(invalid)?;
    let flow = state
        .store
        .held_profile(PROVIDER, &sha256_hex(req.token.trim()), &sha256_hex(&nonce))
        .await?
        .ok_or_else(invalid)?;
    let profile = flow.profile.clone().ok_or_else(invalid)?;
    if !state.config.auth.signup_open {
        return Err(ApiError::forbidden(
            "signup_closed",
            "This server creates accounts by invitation only.",
        ));
    }
    let username = req.username.trim();
    if let Some(m) = username_error(username) {
        return Err(ApiError::field("username", m));
    }
    let name = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&profile.name);
    if name.chars().count() > 100 {
        return Err(ApiError::field("name", "Keep it to 100 characters."));
    }
    let user: User = match state
        .store
        .create_user_from_provider(&flow.id, PROVIDER, &profile, username, name)
        .await
    {
        Ok((u, _)) => u,
        Err(DbError::UsernameTaken) => {
            return Err(ApiError::field("username", "That username is taken."));
        }
        Err(DbError::EmailTaken) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "email_taken",
                "That email now belongs to an account. Sign in to it and link Google from settings.",
            ));
        }
        Err(DbError::IdentityTaken) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "google_linked_elsewhere",
                "That Google account is already linked. Sign in with Google instead.",
            ));
        }
        Err(DbError::PendingGone) => return Err(invalid()),
        Err(e) => return Err(e.into()),
    };
    let [session, known] = start_session(&state, &ctx, &user, SignInMethod::Google, true).await?;
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "auth.signup",
        Some(&user.id),
        json!({ "method": PROVIDER, "login": profile.login }),
    )
    .await;
    let me = me_for(&state, &user.id).await?;
    Ok((jar.add(session).add(known), Json(me)))
}
