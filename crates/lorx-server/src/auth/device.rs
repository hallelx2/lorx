//! Known-device cookies. After a successful sign-in, the browser gets a cookie that says, with
//! the server's signature, "this browser has signed in as this account before". The per-account
//! lockout (repeated wrong passwords) does not apply to such a browser, so an attacker who
//! hammers an account can slow themselves down but cannot lock its owner out.
//! (OWASP's "device cookies" defence against lockout abuse.)

use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::state::AppState;

fn name(secure: bool) -> &'static str {
    if secure {
        "__Host-lorx_device"
    } else {
        "lorx_device"
    }
}

fn sign(secret: &[u8], user_id: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length works for hmac");
    mac.update(b"lorx device v1:");
    mac.update(user_id.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// The cookie marking this browser as known for `user_id`.
pub fn cookie(state: &AppState, user_id: &str) -> Cookie<'static> {
    let secure = state.config.cookies_secure();
    let mut c = Cookie::build((
        name(secure),
        format!("{user_id}.{}", sign(&state.secret, user_id)),
    ))
    .http_only(true)
    .secure(secure)
    .same_site(SameSite::Lax)
    .path("/")
    .build();
    c.set_max_age(cookie::time::Duration::days(365));
    c
}

/// Whether the request's device cookie is a valid one for `user_id`.
pub fn is_known(state: &AppState, jar: &CookieJar, user_id: &str) -> bool {
    let Some(value) = jar
        .get(name(state.config.cookies_secure()))
        .map(|c| c.value().to_owned())
    else {
        return false;
    };
    let Some((uid, sig)) = value.split_once('.') else {
        return false;
    };
    uid == user_id && crate::auth::tokens::constant_time_eq(sig, &sign(&state.secret, user_id))
}
