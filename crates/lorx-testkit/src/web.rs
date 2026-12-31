use std::sync::{Arc, Mutex};

use reqwest::{Method, Response};
use serde_json::Value;

/// A client that behaves like the web app in a browser: keeps cookies, fetches a CSRF token
/// once and sends it on every unsafe request.
#[derive(Clone)]
pub struct WebClient {
    base: String,
    http: reqwest::Client,
    csrf: Arc<Mutex<Option<String>>>,
    user_agent: String,
}

impl WebClient {
    pub fn new(base: String) -> Self {
        Self::with_user_agent(
            base,
            "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0",
        )
    }

    pub fn with_user_agent(base: String, ua: &str) -> Self {
        let http = reqwest::Client::builder()
            .cookie_store(true)
            // Follows redirects as a browser does, but never leaves for the made-up GitHub:
            // tests read where it was sent from the Location header.
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.url().host_str() == Some("github.example") || a.previous().len() > 10 {
                    a.stop()
                } else {
                    a.follow()
                }
            }))
            .user_agent(ua)
            .build()
            .expect("http client");
        Self {
            base,
            http,
            csrf: Arc::new(Mutex::new(None)),
            user_agent: ua.to_owned(),
        }
    }

    /// A second browser on the same server (separate cookies).
    pub fn fresh(&self) -> Self {
        Self::with_user_agent(self.base.clone(), &self.user_agent)
    }

    /// The underlying client, with this browser's cookies (for streaming responses).
    pub fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    /// This browser's CSRF token, fetched once.
    pub async fn csrf(&self) -> String {
        self.csrf_token().await
    }

    /// Any method, with the CSRF header and extra headers (e.g. `x-lorx-step-up`).
    pub async fn send_with(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, String)],
    ) -> Response {
        let token = self.csrf_token().await;
        let mut req = self
            .http
            .request(method, self.url(path))
            .header("x-csrf-token", token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        req.send().await.expect("request")
    }

    async fn csrf_token(&self) -> String {
        if let Some(t) = self.csrf.lock().expect("csrf lock").clone() {
            return t;
        }
        let body: Value = self
            .http
            .get(self.url("/api/v1/auth/csrf"))
            .send()
            .await
            .expect("csrf")
            .json()
            .await
            .expect("csrf json");
        let token = body["token"].as_str().expect("csrf token").to_owned();
        *self.csrf.lock().expect("csrf lock") = Some(token.clone());
        token
    }

    pub async fn get(&self, path: &str) -> Response {
        self.http.get(self.url(path)).send().await.expect("request")
    }

    pub async fn send(&self, method: Method, path: &str, body: Option<Value>) -> Response {
        let token = self.csrf_token().await;
        let mut req = self
            .http
            .request(method, self.url(path))
            .header("x-csrf-token", token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        req.send().await.expect("request")
    }

    /// POST with extra headers (e.g. X-Forwarded-For as a proxy would add it).
    pub async fn post_with(&self, path: &str, body: Value, headers: &[(&str, String)]) -> Response {
        let token = self.csrf_token().await;
        let mut req = self
            .http
            .post(self.url(path))
            .header("x-csrf-token", token)
            .json(&body);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        req.send().await.expect("request")
    }

    pub async fn post(&self, path: &str, body: Value) -> Response {
        self.send(Method::POST, path, Some(body)).await
    }

    /// POST without the CSRF header, as a forged cross-site form would arrive.
    pub async fn post_without_csrf(&self, path: &str, body: Value) -> Response {
        self.http
            .post(self.url(path))
            .json(&body)
            .send()
            .await
            .expect("request")
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }
}
