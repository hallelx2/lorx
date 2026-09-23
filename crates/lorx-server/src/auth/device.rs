//! Known-device cookies. After a successful sign-in the browser gets a cookie saying, with the
//! server's signature, "this browser signed in as this account on this date". The per-account
//! lockout (repeated wrong passwords) does not apply to such a browser, so an attacker hammering
//! an account slows only themselves down and cannot lock its owner out. (OWASP's "device
//! cookies" defence against lockout abuse.)
//!
//! The signature covers the account's security stamp, which changes with the password: after a
//! reset, every device cookie issued before it stops counting. Cookies also expire after a year
//! on the server side, whatever the browser keeps.

use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::Engine as _;
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use lorx_core::User;
use sha2::Sha256;

use crate::state::AppState;

const MAX_AGE_DAYS: i64 = 365;

fn name(secure: bool) -> &'static str {
    if secure {
        "__Host-lorx_device"
    } else {
        "lorx_device"
    }
}

fn sign(secret: &[u8], user: &User, issued: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length works for hmac");
    mac.update(b"lorx device v2\0");
    mac.update(user.id.as_bytes());
    mac.update(b"\0");
    mac.update(user.security_stamp.as_bytes());
    mac.update(b"\0");
    mac.update(issued.to_string().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// The cookie marking this browser as known for `user`.
pub fn cookie(state: &AppState, user: &User) -> Cookie<'static> {
    let secure = state.config.cookies_secure();
    let issued = Utc::now().timestamp();
    let value = format!("{}.{issued}.{}", user.id, sign(&state.secret, user, issued));
    let mut c = Cookie::build((name(secure), value))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .build();
    c.set_max_age(cookie::time::Duration::days(MAX_AGE_DAYS));
    c
}

/// Whether the request carries a valid, current device cookie for `user`.
pub fn is_known(state: &AppState, jar: &CookieJar, user: &User) -> bool {
    let Some(value) = jar
        .get(name(state.config.cookies_secure()))
        .map(|c| c.value().to_owned())
    else {
        return false;
    };
    let mut parts = value.splitn(3, '.');
    let (Some(uid), Some(issued), Some(sig)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let Ok(issued) = issued.parse::<i64>() else {
        return false;
    };
    let age = Utc::now().timestamp() - issued;
    uid == user.id
        && (0..MAX_AGE_DAYS * 86_400).contains(&age)
        && crate::auth::tokens::constant_time_eq(sig, &sign(&state.secret, user, issued))
}
