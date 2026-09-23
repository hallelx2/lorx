//! The session cookie and the extractors handlers use to know who is calling.

use axum::{extract::FromRequestParts, http::request::Parts};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use chrono::Duration;
use lorx_core::{Session, User};

use crate::{auth::tokens::sha256_hex, error::ApiError, state::AppState};

/// Cookie names. With `Secure` cookies the `__Host-` prefix makes the browser refuse any
/// cookie of that name set by a subdomain or over http, so it cannot be planted.
pub fn session_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-lorx_session"
    } else {
        "lorx_session"
    }
}

pub fn csrf_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-lorx_csrf"
    } else {
        "lorx_csrf"
    }
}

/// The cookie that carries a new session.
pub fn session_cookie(state: &AppState, token: String, remember: bool) -> Cookie<'static> {
    let secure = state.config.cookies_secure();
    let mut c = Cookie::build((session_cookie_name(secure), token))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    if remember {
        c.set_max_age(time_duration(Duration::days(
            state.config.auth.remember_days,
        )));
    }
    c
}

/// Removes the session cookie.
pub fn clear_session_cookie(state: &AppState) -> Cookie<'static> {
    let secure = state.config.cookies_secure();
    let mut c = Cookie::build((session_cookie_name(secure), ""))
        .http_only(true)
        .secure(secure)
        .path("/")
        .build();
    c.make_removal();
    c
}

fn time_duration(d: Duration) -> cookie::time::Duration {
    cookie::time::Duration::seconds(d.num_seconds())
}

/// The caller is signed in with a session cookie. Rejects with 401 otherwise.
pub struct CurrentUser {
    pub user: User,
    pub session: Session,
}

pub(crate) async fn from_cookie(
    parts: &mut Parts,
    state: &AppState,
) -> Result<Option<CurrentUser>, ApiError> {
    let jar = CookieJar::from_headers(&parts.headers);
    let name = session_cookie_name(state.config.cookies_secure());
    let Some(token) = jar
        .get(name)
        .map(|c| c.value().to_owned())
        .filter(|t| !t.is_empty())
    else {
        return Ok(None);
    };
    let Some((session, user)) = state
        .store
        .session_by_token_hash(&sha256_hex(&token))
        .await?
    else {
        return Ok(None);
    };
    let a = &state.config.auth;
    state
        .store
        .touch_session(
            &session,
            Duration::hours(a.session_idle_hours),
            Duration::days(a.session_max_days),
        )
        .await?;
    Ok(Some(CurrentUser { user, session }))
}

/// Whether the request carries an `Authorization` header. Such a request is authenticated by
/// that header alone: its cookies are ignored, so a token caller can never borrow a browser
/// session that happens to ride along.
pub(crate) fn has_authorization(parts: &Parts) -> bool {
    parts
        .headers
        .contains_key(axum::http::header::AUTHORIZATION)
}

/// The token in `Authorization: Bearer <token>`, with the scheme matched case-insensitively
/// (RFC 7235). The one parser the CSRF check and the principal extractor share.
pub fn bearer_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    let value = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .trim();
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// The browser session in the request's cookie, whatever else the request carries. Only for
/// signing out: ending the session the cookie names is always safe.
pub struct CookieSession(pub Option<CurrentUser>);

impl FromRequestParts<AppState> for CookieSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(from_cookie(parts, state).await?))
    }
}

pub fn session_required() -> ApiError {
    ApiError::forbidden(
        "session_required",
        "This needs a signed-in browser session, not a token.",
    )
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    /// A browser session, required. A token caller gets 403 `session_required` (or 401 if the
    /// token itself is bad).
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if has_authorization(parts) {
            crate::authz::Principal::from_request_parts(parts, state).await?;
            return Err(session_required());
        }
        from_cookie(parts, state)
            .await?
            .ok_or_else(ApiError::unauthenticated)
    }
}
