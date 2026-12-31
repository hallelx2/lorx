//! Sign in with GitHub (HAL-1479): OAuth 2.0 authorization code flow with PKCE.
//!
//! `GET /auth/github/start` sends the browser to GitHub with a random `state` and a PKCE
//! challenge; `GET /auth/github/callback` comes back with a code. Each flow is stored under the
//! hash of its state, is bound to the browser that started it (a cookie nonce), and is used
//! once: a replayed or forged callback is refused.
//!
//! What the callback does depends on why the flow started:
//! - **Sign in.** A GitHub user already linked to an account signs in to it (no password
//!   needed). A new one confirms a username (GitHub's login is suggested) and gets an account
//!   with GitHub's verified primary email. If that email already belongs to an account, nothing
//!   is linked: the person must sign in to that account first and link GitHub from settings, so
//!   control of a GitHub account never becomes control of a Lorx account.
//! - **Link.** Adds GitHub to the signed-in account.
//! - **Step-up.** For accounts without a password: proving it's you through GitHub.
//!
//! The browser always ends up on the web app, with `?error=<code>` when something went wrong.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::Engine as _;
use lorx_core::{Actor, SignInMethod, User};
use lorx_db::{Error as DbError, FlowIntent, NewOAuthFlow, OAuthFlow, ProviderProfile};
use serde::{Deserialize, Serialize};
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
        session::{CookieSession, CurrentUser},
        step_up,
        tokens::{random_token, sha256_hex},
    },
    config::GitHubConfig,
    error::{ApiError, ApiResult, ErrorBody},
    mail::templates,
    state::AppState,
};

const PROVIDER: &str = "github";
const FLOW_TTL_SECS: i64 = 600;
const CONFIRM_TTL_SECS: i64 = 1800;

fn browser_cookie_name(state: &AppState) -> &'static str {
    if state.config.cookies_secure() {
        "__Host-lorx_oauth"
    } else {
        "lorx_oauth"
    }
}

pub(crate) fn browser_cookie(state: &AppState, nonce: String) -> Cookie<'static> {
    // SameSite=Lax: sent on GitHub's top-level redirect back to the callback.
    let mut c = Cookie::build((browser_cookie_name(state), nonce))
        .http_only(true)
        .secure(state.config.cookies_secure())
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    c.set_max_age(cookie::time::Duration::seconds(CONFIRM_TTL_SECS));
    c
}

pub(crate) fn browser_nonce(state: &AppState, jar: &CookieJar) -> Option<String> {
    jar.get(browser_cookie_name(state))
        .map(|c| c.value().to_owned())
        .filter(|v| !v.is_empty())
}

fn github(state: &AppState) -> ApiResult<&GitHubConfig> {
    state
        .config
        .github
        .as_ref()
        .ok_or_else(|| ApiError::not_found("Sign in with GitHub is not set up on this server."))
}

/// A path in the web app to return to: relative and on this site only (no `//host`, no scheme).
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

/// The web page the browser should land on: `path` (a path on this site, perhaps with a query
/// and a fragment) with `params` added to its query, before any fragment.
fn web_url(state: &AppState, path: &str, params: &[(&str, &str)]) -> String {
    let base = state.config.web_base();
    match reqwest::Url::parse(&format!("{base}{path}")) {
        Ok(mut url) => {
            // `query_pairs_mut` leaves a bare `?` behind when it adds nothing.
            if !params.is_empty() {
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

pub(crate) fn to_web(state: &AppState, path: &str, params: &[(&str, &str)]) -> Response {
    Redirect::to(&web_url(state, path, params)).into_response()
}

/// The sign-in page, with a fragment that opens its sign-in tab.
const SIGN_IN_PAGE: &str = "/register#signin";

#[derive(Serialize, ToSchema)]
pub struct Providers {
    /// Whether "Continue with GitHub" should be shown.
    pub github: bool,
    /// Whether "Continue with Google" should be shown.
    pub google: bool,
    /// Whether GitHub repositories can be connected to run here.
    pub github_app: bool,
}

/// Which sign-in providers this server offers.
#[utoipa::path(get, path = "/auth/providers", tag = "auth", responses((status = 200, body = Providers)))]
pub async fn providers(State(state): State<AppState>) -> Json<Providers> {
    Json(Providers {
        github: state.config.github.is_some(),
        google: state.config.google.is_some(),
        github_app: state.github_app.is_some(),
    })
}

#[derive(Deserialize, IntoParams)]
pub struct StartQuery {
    /// `signin` (default), `link` (add GitHub to your account) or `step_up`.
    pub intent: Option<String>,
    /// A path in the web app to come back to.
    pub return_to: Option<String>,
    /// For `intent=link`: a step-up id from `POST /auth/step-up` (not needed right after
    /// signing in).
    pub step_up: Option<String>,
}

/// Starts signing in (or linking, or stepping up) with GitHub: redirects to GitHub.
#[utoipa::path(
    get,
    path = "/auth/github/start",
    tag = "auth",
    params(StartQuery),
    responses((status = 302, description = "To GitHub"), (status = 401, body = ErrorBody), (status = 404, description = "Not set up", body = ErrorBody))
)]
pub async fn start(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<StartQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let gh = github(&state)?;
    state
        .limits
        .hit_or_pass(
            &format!("github:start:{}", limit_key_for_ip(ctx.ip.as_deref())),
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
            // Linking mints a lasting way into the account: it needs step-up, like any new
            // credential. The page passes the step-up id in the query (a navigation cannot set
            // headers).
            FlowIntent::Link => {
                let mut headers = HeaderMap::new();
                if let Some(id) = q.step_up.as_deref().and_then(|v| v.parse().ok()) {
                    headers.insert(step_up::HEADER, id);
                }
                step_up::require_session(&state, &c.session, &headers).await?;
            }
            // GitHub as step-up is for accounts with no password to re-enter.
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
            oidc_nonce: None,
            ttl: chrono::Duration::seconds(FLOW_TTL_SECS),
        })
        .await?;
    // The browser starts on the web origin (lorx.space proxies /api/v1). `__Host-` cookies
    // set there are not sent to public_url when that is a different host, so the callback
    // must land on the same origin as the start.
    let redirect_uri = format!("{}/api/v1/auth/github/callback", state.config.web_base());
    let mut url = reqwest::Url::parse(&format!("{}/login/oauth/authorize", gh.oauth_base))
        .map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("client_id", &gh.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", "read:user user:email")
        .append_pair("state", &state_token)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("allow_signup", "true");
    let actor = current.as_ref().map_or(Actor::Anonymous, |c| Actor::User {
        id: c.user.id.clone(),
    });
    audit::record_after(
        &state,
        &ctx,
        actor,
        "auth.github_start",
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
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    /// Set by GitHub when the person declined.
    pub error: Option<String>,
}

/// Exchanges the code for a GitHub token (with the PKCE verifier) and reads the person's
/// profile and verified primary email.
async fn fetch_profile(
    state: &AppState,
    gh: &GitHubConfig,
    code: &str,
    verifier: &str,
) -> Result<ProviderProfile, &'static str> {
    let redirect_uri = format!("{}/api/v1/auth/github/callback", state.config.web_base());
    let token: Value = state
        .http
        .post(format!("{}/login/oauth/access_token", gh.oauth_base))
        .header("accept", "application/json")
        .form(&[
            ("client_id", gh.client_id.as_str()),
            ("client_secret", gh.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|_| "github_unreachable")?
        .json()
        .await
        .map_err(|_| "github_failed")?;
    let access = token["access_token"].as_str().ok_or("github_failed")?;
    let get = |path: &str| {
        state
            .http
            .get(format!("{}{path}", gh.api_base))
            .bearer_auth(access)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .send()
    };
    let user: Value = get("/user")
        .await
        .map_err(|_| "github_unreachable")?
        .json()
        .await
        .map_err(|_| "github_failed")?;
    let emails: Value = get("/user/emails")
        .await
        .map_err(|_| "github_unreachable")?
        .json()
        .await
        .map_err(|_| "github_failed")?;
    let id = user["id"].as_u64().ok_or("github_failed")?;
    let login = user["login"].as_str().ok_or("github_failed")?.to_owned();
    let verified_email = emails
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|e| e["primary"] == true && e["verified"] == true)
        })
        .and_then(|e| e["email"].as_str())
        .map(str::to_owned);
    Ok(ProviderProfile {
        provider_user_id: id.to_string(),
        name: user["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .unwrap_or(&login)
            .to_owned(),
        login,
        verified_email,
    })
}

/// Where GitHub sends the browser back.
#[utoipa::path(
    get,
    path = "/auth/github/callback",
    tag = "auth",
    params(CallbackQuery),
    responses((status = 303, description = "Into the web app, with `?error=` on failure"))
)]
pub async fn callback(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let gh = github(&state)?;
    // Every way out is audited with its reason, then sends the browser back to `page`.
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
                "auth.github_failed",
                user.as_deref(),
                json!({ "reason": reason }),
            )
            .await;
            to_web(&state, &page, &[("error", reason)])
        }
    };
    let (Some(state_token), Some(nonce)) = (q.state.as_deref(), browser_nonce(&state, &jar)) else {
        return Ok((jar, fail(SIGN_IN_PAGE.into(), None, "github_state").await));
    };
    let Some(flow) = state
        .store
        .claim_oauth_flow(PROVIDER, &sha256_hex(state_token), &sha256_hex(&nonce))
        .await?
    else {
        return Ok((jar, fail(SIGN_IN_PAGE.into(), None, "github_state").await));
    };
    let page = if flow.intent == FlowIntent::SignIn {
        SIGN_IN_PAGE.to_owned()
    } else {
        flow.return_to.clone()
    };
    // A link or step-up acts for the session that started it: it must still be live, still
    // this browser's, and its account still enabled.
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
                fail(page, flow.user_id.clone(), "github_session_changed").await,
            ));
        }
    }
    if q.error.is_some() {
        return Ok((jar, fail(page, flow.user_id.clone(), "github_denied").await));
    }
    let Some(code) = q.code.as_deref() else {
        return Ok((jar, fail(page, flow.user_id.clone(), "github_failed").await));
    };
    let profile = match fetch_profile(&state, gh, code, &flow.code_verifier).await {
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
            match &linked {
                Some(i) if i.user_id == user_id => {}
                Some(_) => {
                    return Ok((
                        jar,
                        fail(page, Some(user_id), "github_linked_elsewhere").await,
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
                            fail(page, Some(user_id), "github_linked_elsewhere").await,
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
            // A new way into the account: tell its owner, in case it was not them.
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
                    "GitHub",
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
        // Installs carry their own provider name and come back to their own callback.
        FlowIntent::Install => Ok((jar, fail(page, flow.user_id.clone(), "github_state").await)),
        FlowIntent::StepUp => {
            let user_id = flow.user_id.clone().unwrap_or_default();
            let (Some(identity), Some(session_id)) = (
                linked.filter(|i| i.user_id == user_id),
                flow.session_id.clone(),
            ) else {
                return Ok((jar, fail(page, Some(user_id), "github_mismatch").await));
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
            "auth.github_failed",
            None,
            json!({ "reason": reason }),
        )
        .await;
        to_web(state, SIGN_IN_PAGE, &[("error", reason)])
    };
    if let Some(identity) = linked {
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
        let [session, known] = start_session(state, ctx, &user, SignInMethod::Github, true).await?;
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
        return Ok((jar, failed("github_no_verified_email").await));
    };
    if state.store.user_by_email(&email).await?.is_some() {
        // Never link on a matching email: sign in to that account, then link from settings.
        return Ok((jar, failed("github_email_exists").await));
    }
    if !state.config.auth.signup_open {
        return Ok((jar, failed("signup_closed").await));
    }
    // A new person: keep the profile while they confirm a username.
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
    let suggested = suggest_username(state, &profile.login).await?;
    audit::record_after(
        state,
        ctx,
        Actor::Anonymous,
        "auth.github_new",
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
                ("github_token", &token),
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

/// GitHub's login if it is a valid and free Lorx username, else a free variant of it.
async fn suggest_username(state: &AppState, login: &str) -> ApiResult<String> {
    let base: String = login
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(36)
        .collect();
    let base = base.trim_matches('-').to_owned();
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
pub struct CompleteRequest {
    /// The `github_token` from the redirect to `/register`.
    pub token: String,
    pub username: String,
    /// Your name; GitHub's by default.
    pub name: Option<String>,
}

/// Finishes signing up with GitHub: creates the account with the chosen username and signs
/// in. Works once, from the browser that started it, within 30 minutes.
#[utoipa::path(
    post,
    path = "/auth/github/complete",
    tag = "auth",
    request_body = CompleteRequest,
    responses(
        (status = 200, body = Me),
        (status = 400, description = "`invalid_token`: expired, used, or another browser", body = ErrorBody),
        (status = 409, description = "`email_taken` or `github_linked_elsewhere`: something changed meanwhile", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn complete(
    State(state): State<AppState>,
    ctx: RequestContext,
    jar: CookieJar,
    Json(req): Json<CompleteRequest>,
) -> ApiResult<(CookieJar, Json<Me>)> {
    github(&state)?;
    let invalid = || {
        ApiError::bad_request(
            "invalid_token",
            "This sign-up link has expired. Continue with GitHub again.",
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
                "That email now belongs to an account. Sign in to it and link GitHub from settings.",
            ));
        }
        Err(DbError::IdentityTaken) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "github_linked_elsewhere",
                "That GitHub account is already linked. Sign in with GitHub instead.",
            ));
        }
        Err(DbError::PendingGone) => return Err(invalid()),
        Err(e) => return Err(e.into()),
    };
    let [session, known] = start_session(&state, &ctx, &user, SignInMethod::Github, true).await?;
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

#[derive(Serialize, ToSchema)]
pub struct IdentityOut {
    pub id: String,
    /// `github` or `google`
    pub provider: String,
    pub login: String,
    pub email: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub last_used_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct IdentityList {
    pub items: Vec<IdentityOut>,
}

/// Sign-in identities linked to your account.
#[utoipa::path(get, path = "/user/identities", tag = "account", responses((status = 200, body = IdentityList), (status = 401, body = ErrorBody)))]
pub async fn identities(
    State(state): State<AppState>,
    current: CurrentUser,
) -> ApiResult<Json<IdentityList>> {
    let items = state
        .store
        .identities_of(&current.user.id)
        .await?
        .into_iter()
        .map(|i| IdentityOut {
            id: i.id,
            provider: i.provider,
            login: i.login,
            email: i.email,
            created_at: i.created_at,
            last_used_at: i.last_used_at,
        })
        .collect();
    Ok(Json(IdentityList { items }))
}

/// Unlinks a sign-in identity. Needs step-up; refused when it is the account's last way to sign
/// in (no password and no other identity).
#[utoipa::path(
    delete,
    path = "/user/identities/{id}",
    tag = "account",
    params(("id" = String, Path)),
    responses(
        (status = 204),
        (status = 403, description = "`step_up_required`", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`last_sign_in_method`", body = ErrorBody),
    )
)]
pub async fn unlink(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    step_up::require_session(&state, &current.session, &headers).await?;
    match state.store.unlink_identity(&current.user.id, &id).await {
        Ok(true) => {}
        Ok(false) => return Err(ApiError::not_found("Identity not found.")),
        Err(DbError::LastSignInMethod) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "last_sign_in_method",
                "This is how you sign in: set a password or link another account first.",
            ));
        }
        Err(e) => return Err(e.into()),
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: current.user.id.clone(),
        },
        "identity.unlink",
        Some(&current.user.id),
        json!({ "identity": id }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
