//! Who is asking, from where: recorded on sessions and audit events.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{header, request::Parts},
};

use crate::{error::current_request_id, state::AppState};

#[derive(Debug, Clone)]
pub struct RequestContext {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: String,
}

impl FromRequestParts<AppState> for RequestContext {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // X-Forwarded-For is only believed behind a proxy the operator vouches for.
        let forwarded = state
            .config
            .auth
            .trust_forwarded_for
            .then(|| {
                parts
                    .headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
            })
            .flatten()
            .and_then(|v| v.split(',').next())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string());
        let user_agent = parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(400).collect());
        Ok(Self {
            ip: forwarded.or(peer),
            user_agent,
            request_id: current_request_id(),
        })
    }
}

impl RequestContext {
    /// "Firefox on Linux", "bit 0.3.1 on macOS", from the user agent; good enough to recognise
    /// a session in the list, not a fingerprint.
    pub fn device_name(&self) -> String {
        let ua = self.user_agent.as_deref().unwrap_or("");
        let browser = if let Some(v) = ua.split_whitespace().find(|p| p.starts_with("bit/")) {
            v.replacen('/', " ", 1)
        } else if ua.contains("Firefox/") {
            "Firefox".into()
        } else if ua.contains("Edg/") {
            "Edge".into()
        } else if ua.contains("Chrome/") {
            "Chrome".into()
        } else if ua.contains("Safari/") {
            "Safari".into()
        } else if ua.contains("okhttp") || ua.contains("Expo") || ua.contains("lorx-mobile") {
            "Lorx app".into()
        } else if ua.is_empty() {
            "Unknown client".into()
        } else {
            ua.split('/')
                .next()
                .unwrap_or("Unknown client")
                .chars()
                .take(40)
                .collect()
        };
        let os = if ua.contains("iPhone") || ua.contains("iOS") {
            "iPhone"
        } else if ua.contains("Android") {
            "Android"
        } else if ua.contains("Mac OS") || ua.contains("macOS") || ua.contains("Macintosh") {
            "macOS"
        } else if ua.contains("Windows") {
            "Windows"
        } else if ua.contains("Linux") {
            "Linux"
        } else {
            ""
        };
        if os.is_empty() {
            browser
        } else {
            format!("{browser} on {os}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RequestContext;

    fn name(ua: &str) -> String {
        RequestContext {
            ip: None,
            user_agent: Some(ua.into()),
            request_id: String::new(),
        }
        .device_name()
    }

    #[test]
    fn names_common_clients() {
        assert_eq!(
            name("Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0"),
            "Firefox on Linux"
        );
        assert_eq!(
            name(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15"
            ),
            "Safari on macOS"
        );
        assert_eq!(name("bit/0.3.1 (macOS 15; arm64)"), "bit 0.3.1 on macOS");
    }
}
