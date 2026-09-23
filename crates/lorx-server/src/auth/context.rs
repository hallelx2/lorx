//! Who is asking, from where: recorded on sessions and audit events.

use std::net::{IpAddr, SocketAddr};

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
        Ok(Self::from_parts(parts, state))
    }
}

/// The client's address: the connection's peer, or, behind `proxy_hops` trusted proxies, the
/// entry those proxies appended to `X-Forwarded-For`. Entries further left are whatever the
/// client sent and are never believed. Anything that does not parse as an IP falls back to the
/// peer.
pub fn client_ip(
    forwarded_for: Option<&str>,
    peer: Option<IpAddr>,
    proxy_hops: usize,
) -> Option<IpAddr> {
    if proxy_hops == 0 {
        return peer;
    }
    let mut chain: Vec<&str> = forwarded_for
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    peer?;
    // The last proxy connected to us: its address is the peer, the client's is before it.
    chain.push("peer");
    let idx = chain.len().checked_sub(1 + proxy_hops);
    match idx.and_then(|i| chain.get(i)) {
        Some(&entry) => entry.parse::<IpAddr>().ok().or(peer),
        None => peer,
    }
}

impl RequestContext {
    pub fn from_parts(parts: &Parts, state: &AppState) -> Self {
        let forwarded = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok());
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let user_agent = parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(400).collect());
        Self {
            ip: client_ip(forwarded, peer, state.config.auth.proxy_hops).map(|ip| ip.to_string()),
            user_agent,
            request_id: current_request_id(),
        }
    }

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
    fn client_ip_ignores_what_the_client_sends() {
        use super::client_ip;
        let peer = Some("10.0.0.2".parse().unwrap());
        // No trusted proxies: the header is ignored.
        assert_eq!(client_ip(Some("6.6.6.6"), peer, 0), peer);
        // One proxy: it appended the real client last; spoofed entries to the left are ignored.
        assert_eq!(
            client_ip(Some("6.6.6.6, 203.0.113.9"), peer, 1),
            Some("203.0.113.9".parse().unwrap())
        );
        assert_eq!(
            client_ip(Some("203.0.113.9"), peer, 1),
            Some("203.0.113.9".parse().unwrap())
        );
        // Two proxies.
        assert_eq!(
            client_ip(Some("6.6.6.6, 203.0.113.9, 10.0.0.1"), peer, 2),
            Some("203.0.113.9".parse().unwrap())
        );
        // Garbage, or fewer hops than configured: fall back to the peer.
        assert_eq!(client_ip(Some("x".repeat(500).as_str()), peer, 1), peer);
        assert_eq!(client_ip(None, peer, 1), peer);
        assert_eq!(client_ip(Some("203.0.113.9"), peer, 3), peer);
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
