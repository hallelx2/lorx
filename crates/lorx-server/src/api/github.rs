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
        context::RequestContext,
        session::{CookieSession, CurrentUser},
        step_up,
        tokens::{random_token, sha256_hex},
    },
    config::GitHubConfig,
    error::{ApiError, ApiResult, ErrorBody},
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

fn browser_cookie(state: &AppState, nonce: String) -> Cookie<'static> {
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

fn browser_nonce(state: &AppState, jar: &CookieJar) -> Option<String> {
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

fn to_web(state: &AppState, path: &str) -> Response {
    Redirect::to(&format!("{}{path}", state.config.web_base())).into_response()
}

fn with_param(path: &str, key: &str, value: &str) -> String {
    let sep = if path.contains('?') { '&' } else { '?' };
    format!("{path}{sep}{key}={value}")
}

fn fail(state: &AppState, page: &str, code: &str) -> Response {
    to_web(state, &with_param(page, "error", code))
}

#[derive(Serialize, ToSchema)]
pub struct Providers {
    /// Whether "Continue with GitHub" should be shown.
    pub github: bool,
}

/// Which sign-in providers this server offers.
#[utoipa::path(get, path = "/auth/providers", tag = "auth", responses((status = 200, body = Providers)))]
pub async fn providers(State(state): State<AppState>) -> Json<Providers> {
    Json(Providers {
        github: state.config.github.is_some(),
    })
}

#[derive(Deserialize, IntoParams)]
pub struct StartQuery {
    /// `signin` (default), `link` (add GitHub to your account) or `step_up`.
    pub intent: Option<String>,
    /// A path in the web app to come back to.
    pub return_to: Option<String>,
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
    let intent = match q.intent.as_deref() {
        None | Some("signin") => FlowIntent::SignIn,
        Some("link") => FlowIntent::Link,
        Some("step_up") => FlowIntent::StepUp,
        Some(_) => return Err(ApiError::field("intent", "Use signin, link or step_up.")),
    };
    if intent != FlowIntent::SignIn && current.is_none() {
        return Err(ApiError::unauthenticated());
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
            ttl: chrono::Duration::seconds(FLOW_TTL_SECS),
        })
        .await?;
    let redirect_uri = format!("{}/api/v1/auth/github/callback", state.config.public_base());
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
    let redirect_uri = format!("{}/api/v1/auth/github/callback", state.config.public_base());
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
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let gh = github(&state)?;
    let (Some(state_token), Some(nonce)) = (q.state.as_deref(), browser_nonce(&state, &jar)) else {
        audit::record_after(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.github_failed",
            None,
            json!({ "reason": "state" }),
        )
        .await;
        return Ok((jar, fail(&state, "/signin", "github_state")));
    };
    let Some(flow) = state
        .store
        .claim_oauth_flow(&sha256_hex(state_token), &sha256_hex(&nonce))
        .await?
    else {
        audit::record_after(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.github_failed",
            None,
            json!({ "reason": "state" }),
        )
        .await;
        return Ok((jar, fail(&state, "/signin", "github_state")));
    };
    let page = if flow.intent == FlowIntent::SignIn {
        "/signin".to_owned()
    } else {
        flow.return_to.clone()
    };
    if q.error.is_some() {
        audit::record_after(
            &state,
            &ctx,
            Actor::Anonymous,
            "auth.github_failed",
            flow.user_id.as_deref(),
            json!({ "reason": "declined" }),
        )
        .await;
        return Ok((jar, fail(&state, &page, "github_denied")));
    }
    let Some(code) = q.code.as_deref() else {
        return Ok((jar, fail(&state, &page, "github_failed")));
    };
    let profile = match fetch_profile(&state, gh, code, &flow.code_verifier).await {
        Ok(p) => p,
        Err(why) => {
            audit::record_after(
                &state,
                &ctx,
                Actor::Anonymous,
                "auth.github_failed",
                flow.user_id.as_deref(),
                json!({ "reason": why }),
            )
            .await;
            return Ok((jar, fail(&state, &page, why)));
        }
    };
    let linked = state
        .store
        .identity_by_provider_user(PROVIDER, &profile.provider_user_id)
        .await?;
    match flow.intent {
        FlowIntent::SignIn => sign_in(&state, &ctx, jar, &flow, profile, linked).await,
        FlowIntent::Link => {
            let user_id = flow.user_id.clone().unwrap_or_default();
            let result = match &linked {
                Some(i) if i.user_id == user_id => Ok(()),
                Some(_) => Err("github_linked_elsewhere"),
                None => match state
                    .store
                    .link_identity(&user_id, PROVIDER, &profile)
                    .await
                {
                    Ok(_) => Ok(()),
                    Err(DbError::IdentityTaken) => Err("github_linked_elsewhere"),
                    Err(e) => return Err(e.into()),
                },
            };
            match result {
                Ok(()) => {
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
                    Ok((
                        jar,
                        to_web(&state, &with_param(&flow.return_to, "linked", PROVIDER)),
                    ))
                }
                Err(code) => {
                    audit::record_after(
                        &state,
                        &ctx,
                        Actor::User {
                            id: user_id.clone(),
                        },
                        "auth.github_failed",
                        Some(&user_id),
                        json!({ "reason": code }),
                    )
                    .await;
                    Ok((jar, fail(&state, &flow.return_to, code)))
                }
            }
        }
        FlowIntent::StepUp => {
            let user_id = flow.user_id.clone().unwrap_or_default();
            let (Some(identity), Some(session_id)) = (
                linked.filter(|i| i.user_id == user_id),
                flow.session_id.clone(),
            ) else {
                audit::record_after(
                    &state,
                    &ctx,
                    Actor::User {
                        id: user_id.clone(),
                    },
                    "auth.step_up_failed",
                    Some(&user_id),
                    json!({ "reason": "github_mismatch" }),
                )
                .await;
                return Ok((jar, fail(&state, &flow.return_to, "github_mismatch")));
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
                to_web(&state, &with_param(&flow.return_to, "step_up", &step_up_id)),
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
    if let Some(identity) = linked {
        let user = state
            .store
            .user_by_id(&identity.user_id)
            .await?
            .filter(|u| u.disabled_at.is_none());
        let Some(user) = user else {
            return Ok((jar, fail(state, "/signin", "account_disabled")));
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
        return Ok((jar.add(session).add(known), to_web(state, &flow.return_to)));
    }
    let Some(email) = profile.verified_email.clone() else {
        return Ok((jar, fail(state, "/signin", "github_no_verified_email")));
    };
    if state.store.user_by_email(&email).await?.is_some() {
        // Never link on a matching email: sign in to that account, then link from settings.
        audit::record_after(
            state,
            ctx,
            Actor::Anonymous,
            "auth.github_failed",
            None,
            json!({ "reason": "email_exists" }),
        )
        .await;
        return Ok((jar, fail(state, "/signin", "github_email_exists")));
    }
    if !state.config.auth.signup_open {
        return Ok((jar, fail(state, "/signin", "signup_closed")));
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
    let mut url = reqwest::Url::parse(&format!("{}/signup/github", state.config.web_base()))
        .map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("token", &token)
        .append_pair("username", &suggested)
        .append_pair("name", &profile.name);
    Ok((jar, Redirect::to(url.as_str()).into_response()))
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
    /// The `token` from the `/signup/github` redirect.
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
        .held_profile(&sha256_hex(req.token.trim()), &sha256_hex(&nonce))
        .await?
        .ok_or_else(invalid)?;
    let profile = flow.profile.clone().ok_or_else(invalid)?;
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
    /// `github`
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
