//! Cross-site request forgery protection, by double submit: a random token lives in a cookie
//! and must also arrive in the `x-csrf-token` header on every unsafe request that relies on
//! cookies. A page on another site can make the browser send the cookie, but cannot read it, so
//! it cannot set the header. Requests authenticated with a bearer token carry no cookies worth
//! forging and are exempt.
//!
//! The token is also returned in the body of `GET /api/v1/auth/csrf`, so a web app served from
//! a different origin than the API (the cookie is then unreadable to its scripts) can still
//! send it.

use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};

use crate::{
    auth::{session::csrf_cookie_name, tokens},
    error::ApiError,
    state::AppState,
};

pub const HEADER: &str = "x-csrf-token";

/// The cookie that carries a CSRF token. Readable by scripts on purpose (double submit).
pub fn csrf_cookie(state: &AppState, token: String) -> Cookie<'static> {
    let secure = state.config.cookies_secure();
    let mut c = Cookie::build((csrf_cookie_name(secure), token))
        .http_only(false)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    c.set_max_age(cookie::time::Duration::days(365));
    c
}

/// The token in the request's cookie, if any.
pub fn token_from(jar: &CookieJar, state: &AppState) -> Option<String> {
    jar.get(csrf_cookie_name(state.config.cookies_secure()))
        .map(|c| c.value().to_owned())
        .filter(|t| !t.is_empty())
}

pub fn new_token() -> String {
    tokens::random_token()
}

/// Rejects unsafe cookie-authenticated requests whose header does not match the cookie.
pub async fn enforce(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let unsafe_method = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let bearer = crate::auth::session::bearer_token(req.headers()).is_some();
    // These endpoints never read cookies (devices and runners authenticate with codes and
    // tokens in the body), so there is no ambient credential to forge. Named exactly, so a
    // future cookie-authenticated page (a consent screen) is not exempted by accident.
    let oauth = matches!(
        req.uri().path(),
        "/api/v1/oauth/device/code"
            | "/api/v1/oauth/token"
            | "/api/v1/oauth/revoke"
            | "/api/v1/runner/register"
            | "/api/v1/github/app/webhook"
    );
    if unsafe_method && !bearer && !oauth {
        let jar = CookieJar::from_headers(req.headers());
        let cookie = token_from(&jar, &state);
        let header = req
            .headers()
            .get(HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let ok = matches!((&cookie, &header), (Some(c), Some(h)) if tokens::constant_time_eq(c, h));
        if !ok {
            return ApiError::new(
                StatusCode::FORBIDDEN,
                "csrf_failed",
                "Missing or wrong x-csrf-token header. Fetch one from GET /api/v1/auth/csrf.",
            )
            .into_response();
        }
    }
    next.run(req).await
}
