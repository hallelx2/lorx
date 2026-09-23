//! A stand-in for GitHub's OAuth and user API, for sign-in tests. It checks what GitHub checks:
//! the client credentials, that a code is used once and for the redirect it was issued to, and
//! the PKCE verifier against the challenge.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;
use sha2::Digest;

pub const CLIENT_ID: &str = "test-client";
pub const CLIENT_SECRET: &str = "test-secret";

/// Who "GitHub" says the person is.
#[derive(Debug, Clone)]
pub struct GitHubUser {
    pub id: u64,
    pub login: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
}

struct Grant {
    challenge: String,
    redirect_uri: String,
}

#[derive(Default)]
struct Inner {
    user: Option<GitHubUser>,
    codes: HashMap<String, Grant>,
    tokens: HashMap<String, GitHubUser>,
    next: u64,
}

#[derive(Clone)]
pub struct MockGitHub {
    addr: SocketAddr,
    inner: Arc<Mutex<Inner>>,
}

impl MockGitHub {
    pub async fn start() -> Self {
        let inner = Arc::new(Mutex::new(Inner::default()));
        let app = Router::new()
            .route("/login/oauth/authorize", get(authorize))
            .route("/login/oauth/access_token", post(access_token))
            .route("/user", get(user))
            .route("/user/emails", get(emails))
            .with_state(inner.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { addr, inner }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The person who will "sign in to GitHub" next.
    pub fn sign_in_as(&self, user: GitHubUser) {
        self.inner.lock().unwrap().user = Some(user);
    }
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    client_id: String,
    redirect_uri: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
}

async fn authorize(
    State(inner): State<Arc<Mutex<Inner>>>,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if q.client_id != CLIENT_ID || q.code_challenge_method != "S256" {
        return (StatusCode::BAD_REQUEST, "bad authorize request").into_response();
    }
    let mut inner = inner.lock().unwrap();
    inner.next += 1;
    let code = format!("code-{}", inner.next);
    inner.codes.insert(
        code.clone(),
        Grant {
            challenge: q.code_challenge,
            redirect_uri: q.redirect_uri.clone(),
        },
    );
    // The person approves at once.
    Redirect::to(&format!("{}?code={code}&state={}", q.redirect_uri, q.state)).into_response()
}

#[derive(Deserialize)]
struct TokenForm {
    client_id: String,
    client_secret: String,
    code: String,
    redirect_uri: String,
    code_verifier: String,
}

async fn access_token(
    State(inner): State<Arc<Mutex<Inner>>>,
    Form(f): Form<TokenForm>,
) -> Response {
    let mut inner = inner.lock().unwrap();
    let bad = |e: &str| Json(json!({ "error": e })).into_response();
    if f.client_id != CLIENT_ID || f.client_secret != CLIENT_SECRET {
        return bad("incorrect_client_credentials");
    }
    let Some(grant) = inner.codes.remove(&f.code) else {
        return bad("bad_verification_code");
    };
    if grant.redirect_uri != f.redirect_uri {
        return bad("redirect_uri_mismatch");
    }
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(f.code_verifier.as_bytes()));
    if challenge != grant.challenge {
        return bad("bad_verification_code");
    }
    let Some(user) = inner.user.clone() else {
        return bad("access_denied");
    };
    inner.next += 1;
    let token = format!("gho_mock{}", inner.next);
    inner.tokens.insert(token.clone(), user);
    Json(json!({ "access_token": token, "token_type": "bearer", "scope": "read:user,user:email" }))
        .into_response()
}

fn caller(inner: &Inner, headers: &HeaderMap) -> Option<GitHubUser> {
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("token "))?;
    inner.tokens.get(token).cloned()
}

async fn user(State(inner): State<Arc<Mutex<Inner>>>, headers: HeaderMap) -> Response {
    let inner = inner.lock().unwrap();
    match caller(&inner, &headers) {
        Some(u) => Json(json!({ "id": u.id, "login": u.login, "name": u.name })).into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn emails(State(inner): State<Arc<Mutex<Inner>>>, headers: HeaderMap) -> Response {
    let inner = inner.lock().unwrap();
    match caller(&inner, &headers) {
        Some(u) => Json(json!([
            { "email": format!("{}@users.noreply.github.com", u.login), "primary": false, "verified": true },
            { "email": u.email, "primary": true, "verified": u.email_verified },
        ]))
        .into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}
