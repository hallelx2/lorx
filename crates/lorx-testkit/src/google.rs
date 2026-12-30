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
}

#[derive(Clone)]
pub struct MockGoogle {
    addr: SocketAddr,
    inner: Arc<Mutex<Inner>>,
}

/// RSA key used only by this mock. The matching public numbers are served as JWKS.
const PRIVATE_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCaG7adMhU9Fc1q
XrEmQ1wELqkB2l8fWSz58lvPNYlUvNU4ec3K62vudND5BiwtiFWzthelbtvhJebP
UJROYECfv3DzEQezvOodzm6NjGuKQtO23Id3mUgxHiXOqZYdfqI0xhZZR2u7TSDT
Ocep2qEx/z8pShIcZCWbs45PgPWwJDxCufCnUUj3+msTMxlsqDVuf3F3tRifFlrg
mxsxeUo7pxFAri6QDoXO8soZnAdanU/4XhJ5YvQHA+v8hw8BmBp7JjvVHhWqEUIO
YB7n0aOW7aHlQ3NoDSQhcHCIrUXXwcKkPODBAbuWla59vaCZm2M9PkBFKP8XTJnf
pJjwxQRXAgMBAAECggEAKvecIFME8e2gws4ZBUqVnsLls1MP330tGZlVuL28BwjJ
SEBJvRCLnMYsN6pdaeqPvpYAHMt+edVn95iHaRzUF9Y4J0UxyQ7clafnUgb7Oubs
AZmWGaX+p1c5AlhtNtcGYcFzHLxZkLTt+IatITIIbJi2owv4ZbsUc0eKX6dcmRnq
DjTzANp00VSh8gyriOdYLIaSddaFUKQa5Wa2Dy/gqGEc7Gl6cft2GmBWlva1GMT+
DFs5yhFVi1GinTwdnTzRhAeI/2sZMRDqsbDWYcr16YdEmhJtGOgk/U7CbY9xBV17
3OhmdwYXk0M8kex8jW6YYRJWiB/4CWDr96vQv6WxyQKBgQDZeo+9vl4Y3MorSvKd
jwXiQV0DNou1DeAUj4ZyQR28imfULC7iUHOPojV3pMBvIXWkMs/bS5broYzx3IY0
5O1HmNrcF+TXLF6Jl4wQlO3VVPUHWEkmYVo/Gc+fW2gywWnuhTGd0qOL7ow72WfL
2gqG6wL8OC0wEi82L9brGPQc+QKBgQC1Z6fxnI2lqwuNggKw5mnCCIIydB3kOE4M
oUQiPzp/r4bo/3n4D+qJte1wumZe/gKNwAgdl6C0daTY3eZ8sAF1dab2/HFlKBoM
cHlsZmMc4fbWLEshQsjrhi9m3ttjVwjmPOVYRtAi2J6hRbsqpwvLjHuJK5FWIsD5
SRknGecPzwKBgAtpegd76NYnJ9izux13dtiTk3zqrNQYYUzS5zwxnIzbOm2Qz/kC
Pb4oxeN8Wri6KcEvBWc9hTLiLFI4vzYhWS4roDhybIi6BE/2CtyH5B8QsTbsdBI2
g5TSFuoG0uXu7k8c4Cim9/wMzYEKfH7e9zRzOpnfnMdr/Nw8EGwPyCeJAoGAYBF0
BGVHMmwh4x/t8ucjLOm6oaOSzPDwjIm+/nADt+kqBix92Fv9dk6NXzynyDi2+4Cu
C5XoOolu8paZYIEJVL4o3PYVy19wZBQQidKzPHGCeivc4dFvfCOE6PKutq45/UxU
nOprgXi8kWXPWCg8+9/68ErNXhNrpNkMZAO4tUsCgYEAyqAFqO6gzF4hXbZgR1fH
L/DwM/v+eSAg+I5yVfeoMDUyKRACyepEbxsLabeGa9p/mAOxrbKusBue9otEv4xc
b37ps5j6Lfu+R+6b5YMR8LoGPfYzPcHNUWaRuXxiSJ9FqGYGcAEQTWFCNv6Z5dBl
no0bHpCLfJNDtN/9nY1XBhg=
-----END PRIVATE KEY-----
";

const JWK_N: &str = "mhu2nTIVPRXNal6xJkNcBC6pAdpfH1ks-fJbzzWJVLzVOHnNyutr7nTQ-QYsLYhVs7YXpW7b4SXmz1CUTmBAn79w8xEHs7zqHc5ujYxrikLTttyHd5lIMR4lzqmWHX6iNMYWWUdru00g0znHqdqhMf8_KUoSHGQlm7OOT4D1sCQ8Qrnwp1FI9_prEzMZbKg1bn9xd7UYnxZa4JsbMXlKO6cRQK4ukA6FzvLKGZwHWp1P-F4SeWL0BwPr_IcPAZgaeyY71R4VqhFCDmAe59Gjlu2h5UNzaA0kIXBwiK1F18HCpDzgwQG7lpWufb2gmZtjPT5ARSj_F0yZ36SY8MUEVw";
const JWK_E: &str = "AQAB";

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
    let key = EncodingKey::from_rsa_pem(PRIVATE_PEM.as_bytes()).expect("test rsa key");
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

async fn certs() -> Json<serde_json::Value> {
    Json(json!({
        "keys": [{
            "kty": "RSA",
            "alg": "RS256",
            "use": "sig",
            "kid": KID,
            "n": JWK_N,
            "e": JWK_E,
        }]
    }))
}
