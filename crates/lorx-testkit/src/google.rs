//! A stand-in for Google's OpenID Connect endpoints, for sign-in tests. It checks the client
//! credentials, that a code is used once and for the redirect it was issued to, the PKCE
//! verifier, and it signs an ID token whose nonce matches the authorize request.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::Engine as _;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rsa::{RsaPrivateKey, pkcs8::EncodePrivateKey, rand_core::OsRng, traits::PublicKeyParts};
use serde::Deserialize;
use serde_json::json;
use sha2::Digest;

pub const CLIENT_ID: &str = "google-test-client";
pub const CLIENT_SECRET: &str = "google-test-secret";
const KID: &str = "test-google-key";

/// Who "Google" says the person is.
#[derive(Debug, Clone)]
pub struct GoogleUser {
    pub sub: String,
    pub email: String,
    pub email_verified: bool,
    pub name: String,
}

struct Grant {
    challenge: String,
    redirect_uri: String,
    nonce: String,
}

#[derive(Default)]
struct Inner {
    user: Option<GoogleUser>,
    codes: HashMap<String, Grant>,
    next: u64,
    issuer: String,
    wrong_nonce: bool,
    signing_pem: String,
    jwk_n: String,
    jwk_e: String,
}

#[derive(Clone)]
pub struct MockGoogle {
    addr: SocketAddr,
    inner: Arc<Mutex<Inner>>,
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A fresh RSA key for this mock only. Nothing is committed: the matching public
/// numbers are served as JWKS for the life of the process.
fn mock_key() -> (String, String, String) {
    let key = RsaPrivateKey::new(&mut OsRng, 2048).expect("test rsa key");
    let pem = key
        .to_pkcs8_pem(Default::default())
        .expect("test rsa pem")
        .to_string();
    (
        pem,
        b64url(&key.n().to_bytes_be()),
        b64url(&key.e().to_bytes_be()),
    )
}

impl MockGoogle {
    pub async fn start() -> Self {
        let inner = Arc::new(Mutex::new(Inner::default()));
        let app = Router::new()
            .route("/o/oauth2/v2/auth", get(authorize))
            .route("/token", post(token))
            .route("/certs", get(certs))
            .with_state(inner.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        {
            let mut inner = inner.lock().unwrap();
            inner.issuer = format!("http://{addr}");
            let (pem, n, e) = mock_key();
            inner.signing_pem = pem;
            inner.jwk_n = n;
            inner.jwk_e = e;
        }
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { addr, inner }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn issuer(&self) -> String {
        self.base_url()
    }

    pub fn token_url(&self) -> String {
        format!("{}/token", self.base_url())
    }

    pub fn jwks_url(&self) -> String {
        format!("{}/certs", self.base_url())
    }

    /// The person who will "sign in to Google" next.
    pub fn sign_in_as(&self, user: GoogleUser) {
        self.inner.lock().unwrap().user = Some(user);
    }

    /// The next ID token carries a nonce that does not match the authorize request.
    pub fn send_wrong_nonce(&self) {
        self.inner.lock().unwrap().wrong_nonce = true;
    }
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    client_id: String,
    redirect_uri: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
    nonce: String,
    response_type: String,
}

async fn authorize(
    State(inner): State<Arc<Mutex<Inner>>>,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if q.client_id != CLIENT_ID
        || q.code_challenge_method != "S256"
        || q.response_type != "code"
        || q.nonce.is_empty()
    {
        return (StatusCode::BAD_REQUEST, "bad authorize request").into_response();
    }
    let mut inner = inner.lock().unwrap();
    inner.next += 1;
    let code = format!("gcode-{}", inner.next);
    inner.codes.insert(
        code.clone(),
        Grant {
            challenge: q.code_challenge,
            redirect_uri: q.redirect_uri.clone(),
            nonce: q.nonce,
        },
    );
    Redirect::to(&format!("{}?code={code}&state={}", q.redirect_uri, q.state)).into_response()
}

#[derive(Deserialize)]
struct TokenForm {
    client_id: String,
    client_secret: String,
    code: String,
    redirect_uri: String,
    code_verifier: String,
    grant_type: String,
}

async fn token(State(inner): State<Arc<Mutex<Inner>>>, Form(f): Form<TokenForm>) -> Response {
    let mut inner = inner.lock().unwrap();
    let bad = |e: &str| Json(json!({ "error": e })).into_response();
    if f.client_id != CLIENT_ID || f.client_secret != CLIENT_SECRET {
        return bad("invalid_client");
    }
    if f.grant_type != "authorization_code" {
        return bad("unsupported_grant_type");
    }
    let Some(grant) = inner.codes.remove(&f.code) else {
        return bad("invalid_grant");
    };
    if grant.redirect_uri != f.redirect_uri {
        return bad("redirect_uri_mismatch");
    }
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(f.code_verifier.as_bytes()));
    if challenge != grant.challenge {
        return bad("invalid_grant");
    }
    let Some(user) = inner.user.clone() else {
        return bad("access_denied");
    };
    let now = chrono::Utc::now().timestamp();
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(KID.into());
    let claims = json!({
        "iss": inner.issuer,
        "aud": CLIENT_ID,
        "azp": CLIENT_ID,
        "sub": user.sub,
        "email": user.email,
        "email_verified": user.email_verified,
        "name": user.name,
        "nonce": if inner.wrong_nonce { "not-the-nonce".into() } else { grant.nonce },
        "iat": now,
        "exp": now + 3600,
    });
    let key = EncodingKey::from_rsa_pem(inner.signing_pem.as_bytes()).expect("test rsa key");
    inner.wrong_nonce = false;
    let id_token = jsonwebtoken::encode(&header, &claims, &key).expect("sign id token");
    Json(json!({
        "access_token": "ya29.mock",
        "token_type": "Bearer",
        "expires_in": 3600,
        "id_token": id_token,
    }))
    .into_response()
}

async fn certs(State(inner): State<Arc<Mutex<Inner>>>) -> Json<serde_json::Value> {
    let inner = inner.lock().unwrap();
    Json(json!({
        "keys": [{
            "kty": "RSA",
            "alg": "RS256",
            "use": "sig",
            "kid": KID,
            "n": inner.jwk_n,
            "e": inner.jwk_e,
        }]
    }))
}
