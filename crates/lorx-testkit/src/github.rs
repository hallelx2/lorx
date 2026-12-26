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

/// A recorded GitHub Check Run.
#[derive(Debug, Clone)]
pub struct RecordedCheck {
    pub id: i64,
    pub owner: String,
    pub repo: String,
    pub name: String,
    pub head_sha: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
    pub external_id: Option<String>,
}

struct AppInner {
    tokens: HashMap<String, i64>,
    checks: Vec<RecordedCheck>,
    permissions: HashMap<String, String>,
    fail_updates: u32,
    next_token: u64,
    next_check: i64,
    last_jwt: Option<String>,
}

/// A stand-in for a GitHub App: installation tokens, Check Runs, and bare git repositories
/// fetched over `file://`.
#[derive(Clone)]
pub struct MockGitHubApp {
    addr: SocketAddr,
    inner: Arc<Mutex<AppInner>>,
    git_root: Arc<tempfile::TempDir>,
}

pub const APP_ID: &str = "42";
pub const WEBHOOK_SECRET: &str = "test-webhook-secret";
pub const INSTALLATION_ID: i64 = 99;

impl MockGitHubApp {
    pub async fn start() -> Self {
        let inner = Arc::new(Mutex::new(AppInner {
            tokens: HashMap::new(),
            checks: Vec::new(),
            permissions: HashMap::new(),
            fail_updates: 0,
            next_token: 0,
            next_check: 1000,
            last_jwt: None,
        }));
        let git_root = Arc::new(tempfile::tempdir().expect("git root"));
        let app = Router::new()
            .route(
                "/app/installations/{id}/access_tokens",
                post(installation_token),
            )
            .route("/repos/{owner}/{repo}/installation", get(repo_installation))
            .route(
                "/repos/{owner}/{repo}/collaborators/{username}/permission",
                get(collaborator_permission),
            )
            .route("/repos/{owner}/{repo}/check-runs", post(create_check))
            .route(
                "/repos/{owner}/{repo}/commits/{sha}/check-runs",
                get(list_checks),
            )
            .route(
                "/repos/{owner}/{repo}/check-runs/{id}",
                axum::routing::patch(update_check),
            )
            .with_state(MockState {
                inner: inner.clone(),
                git_root: git_root.clone(),
                installation_id: INSTALLATION_ID,
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            addr,
            inner,
            git_root,
        }
    }

    pub fn api_base(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// `file:///…` directory that holds `<owner>/<name>.git`.
    pub fn git_base(&self) -> String {
        format!("file://{}", self.git_root.path().display())
    }

    /// Creates a bare GitHub repository with `files` committed on `main`, and `refs/pull/1/head`
    /// pointing at that commit. Returns the commit sha.
    pub fn put_repo(&self, owner: &str, name: &str, files: &[(&str, &str)]) -> String {
        self.put_repo_on(owner, name, "main", files, Some(1))
    }

    /// Like [`put_repo`], on `branch`, optionally updating `refs/pull/<n>/head`.
    pub fn put_repo_on(
        &self,
        owner: &str,
        name: &str,
        branch: &str,
        files: &[(&str, &str)],
        pull: Option<u64>,
    ) -> String {
        let work = tempfile::tempdir().expect("work");
        let git = crate::git::Git::new(work.path());
        git.run(&["init", "-qb", branch]);
        for (path, text) in files {
            let p = work.path().join(path);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, text).unwrap();
        }
        git.run(&["add", "-A"]);
        git.run(&["commit", "-qm", "init"]);
        let sha = git.run(&["rev-parse", "HEAD"]);
        let dest = self.git_root.path().join(owner).join(format!("{name}.git"));
        if dest.exists() {
            let bare = crate::git::Git::new(&dest);
            git.run(&[
                "push",
                "-q",
                "--force",
                dest.to_str().unwrap(),
                &format!("HEAD:refs/heads/{branch}"),
            ]);
            if let Some(n) = pull {
                bare.run(&["update-ref", &format!("refs/pull/{n}/head"), &sha]);
            }
        } else {
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            git.run(&[
                "clone",
                "-q",
                "--bare",
                work.path().to_str().unwrap(),
                dest.to_str().unwrap(),
            ]);
            if let Some(n) = pull {
                crate::git::Git::new(&dest).run(&[
                    "update-ref",
                    &format!("refs/pull/{n}/head"),
                    &sha,
                ]);
            }
        }
        sha
    }

    pub fn checks(&self) -> Vec<RecordedCheck> {
        self.inner.lock().unwrap().checks.clone()
    }

    pub fn last_jwt(&self) -> Option<String> {
        self.inner.lock().unwrap().last_jwt.clone()
    }

    /// GitHub permission for `login` on every repository. The default is `admin`.
    pub fn set_permission(&self, login: &str, permission: &str) {
        self.inner
            .lock()
            .unwrap()
            .permissions
            .insert(login.to_ascii_lowercase(), permission.to_owned());
    }

    /// The next `n` Check Run updates fail, so recovery can be tested.
    pub fn fail_check_updates(&self, n: u32) {
        self.inner.lock().unwrap().fail_updates = n;
    }

    /// Hides the bare GitHub repository so a fetch fails until [`restore_repo`].
    pub fn hide_repo(&self, owner: &str, name: &str) {
        let dest = self.git_root.path().join(owner).join(format!("{name}.git"));
        let hidden = self
            .git_root
            .path()
            .join(owner)
            .join(format!("{name}.git.hidden"));
        let _ = std::fs::rename(dest, hidden);
    }

    /// Puts back a repository hidden with [`hide_repo`].
    pub fn restore_repo(&self, owner: &str, name: &str) {
        let dest = self.git_root.path().join(owner).join(format!("{name}.git"));
        let hidden = self
            .git_root
            .path()
            .join(owner)
            .join(format!("{name}.git.hidden"));
        let _ = std::fs::rename(hidden, dest);
    }
}

#[derive(Clone)]
struct MockState {
    inner: Arc<Mutex<AppInner>>,
    git_root: Arc<tempfile::TempDir>,
    installation_id: i64,
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    auth.strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("token "))
        .map(str::to_owned)
}

async fn installation_token(
    State(state): State<MockState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(jwt) = bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if jwt.split('.').count() != 3 {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut inner = state.inner.lock().unwrap();
    inner.last_jwt = Some(jwt);
    inner.next_token += 1;
    let token = format!("ghs_mock{}", inner.next_token);
    inner.tokens.insert(token.clone(), id);
    Json(json!({
        "token": token,
        "expires_at": "2099-01-01T00:00:00Z",
    }))
    .into_response()
}

async fn repo_installation(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(jwt) = bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if jwt.split('.').count() != 3 {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    state.inner.lock().unwrap().last_jwt = Some(jwt);
    let dest = state
        .git_root
        .path()
        .join(&owner)
        .join(format!("{repo}.git"));
    if !dest.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({ "id": state.installation_id })).into_response()
}

async fn collaborator_permission(
    State(state): State<MockState>,
    axum::extract::Path((_owner, _repo, username)): axum::extract::Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let permission = inner
        .permissions
        .get(&username.to_ascii_lowercase())
        .cloned()
        .unwrap_or_else(|| "admin".into());
    Json(json!({
        "permission": permission,
        "role_name": permission,
        "user": { "login": username },
    }))
    .into_response()
}

fn installation_of(inner: &AppInner, headers: &HeaderMap) -> Option<i64> {
    let token = bearer(headers)?;
    inner.tokens.get(&token).copied()
}

#[derive(Deserialize)]
struct CheckBody {
    name: Option<String>,
    head_sha: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    details_url: Option<String>,
    external_id: Option<String>,
}

#[derive(Deserialize)]
struct CheckQuery {
    check_name: Option<String>,
}

async fn create_check(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<CheckBody>,
) -> Response {
    let mut inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    inner.next_check += 1;
    let id = inner.next_check;
    inner.checks.push(RecordedCheck {
        id,
        owner,
        repo,
        name: body.name.unwrap_or_default(),
        head_sha: body.head_sha.unwrap_or_default(),
        status: body.status.unwrap_or_else(|| "queued".into()),
        conclusion: body.conclusion,
        details_url: body.details_url,
        external_id: body.external_id,
    });
    Json(json!({ "id": id })).into_response()
}

async fn list_checks(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, sha)): axum::extract::Path<(String, String, String)>,
    Query(q): Query<CheckQuery>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let checks: Vec<_> = inner
        .checks
        .iter()
        .filter(|c| c.owner == owner && c.repo == repo && c.head_sha == sha)
        .filter(|c| q.check_name.as_ref().is_none_or(|n| c.name == *n))
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "head_sha": c.head_sha,
                "status": c.status,
                "conclusion": c.conclusion,
                "external_id": c.external_id,
            })
        })
        .collect();
    Json(json!({ "total_count": checks.len(), "check_runs": checks })).into_response()
}

async fn update_check(
    State(state): State<MockState>,
    axum::extract::Path((_owner, _repo, id)): axum::extract::Path<(String, String, i64)>,
    headers: HeaderMap,
    Json(body): Json<CheckBody>,
) -> Response {
    let mut inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if inner.fail_updates > 0 {
        inner.fail_updates -= 1;
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Some(check) = inner.checks.iter_mut().find(|c| c.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(s) = body.status {
        check.status = s;
    }
    if body.conclusion.is_some() {
        check.conclusion = body.conclusion;
    }
    if body.details_url.is_some() {
        check.details_url = body.details_url;
    }
    Json(json!({ "id": id })).into_response()
}
