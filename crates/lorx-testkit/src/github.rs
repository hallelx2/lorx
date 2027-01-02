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

/// A recorded GitHub pull request comment.
#[derive(Debug, Clone)]
pub struct RecordedComment {
    pub id: i64,
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub body: String,
    pub user: String,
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
    /// `output.summary`: the text GitHub shows on the check's page.
    pub summary: Option<String>,
}

/// GitHub's numeric id for `login`, in the mock. The same login always has the same id until
/// [`MockGitHubApp::reassign_login`] gives it to someone else.
pub fn github_user_id(login: &str) -> u64 {
    login
        .to_ascii_lowercase()
        .bytes()
        .fold(7, |n, b| (n * 31 + u64::from(b)) % 1_000_003)
        + 1
}

/// An installation of the App, as the mock knows it.
#[derive(Clone)]
struct MockInstallation {
    account: String,
    account_type: String,
    suspended: bool,
    /// `None`: every repository of the account. Otherwise only these `owner/name`.
    repos: Option<Vec<String>>,
}

struct AppInner {
    installations: HashMap<i64, MockInstallation>,
    repo_permissions: HashMap<(String, String), String>,
    reassigned: HashMap<String, u64>,
    down: bool,
    slow: std::time::Duration,
    broken: Option<String>,
    public_repos: std::collections::HashSet<String>,
    /// When set, the next repository lookup waits here and then answers with the
    /// visibility it saw when it started.
    hold_repo: Option<std::sync::Arc<tokio::sync::Notify>>,
    repo_waiting: std::sync::Arc<tokio::sync::Notify>,
    repo_lookup_started: bool,
    tokens: HashMap<String, i64>,
    checks: Vec<RecordedCheck>,
    check_updates: u64,
    permissions: HashMap<String, String>,
    fail_updates: u32,
    next_token: u64,
    next_check: i64,
    last_jwt: Option<String>,
    /// Pull request state by `owner/name#n`. Missing means open.
    pulls: HashMap<(String, String, u64), String>,
    comments: Vec<RecordedComment>,
    next_comment: i64,
    /// When set, listing, creating and editing pull request comments answers 403.
    deny_pr_write: bool,
    fail_comment_writes: u32,
    comment_creates: u64,
    comment_updates: u64,
    extra_checks: Vec<ValueCheck>,
    statuses: Vec<ValueStatus>,
    deployments: Vec<ValueDeployment>,
    fail_external: bool,
}

/// A check run another GitHub App reported, as the mock lists it.
#[derive(Clone)]
pub struct ValueCheck {
    pub id: i64,
    pub owner: String,
    pub repo: String,
    pub name: String,
    pub head_sha: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
    pub html_url: Option<String>,
    pub app_id: i64,
    pub app_slug: String,
    pub app_name: String,
}

/// A commit status another integration reported.
#[derive(Clone)]
pub struct ValueStatus {
    pub id: i64,
    pub owner: String,
    pub repo: String,
    pub sha: String,
    pub context: String,
    pub state: String,
    pub target_url: Option<String>,
    pub description: Option<String>,
}

/// A deployment and its latest status.
#[derive(Clone)]
pub struct ValueDeployment {
    pub id: i64,
    pub owner: String,
    pub repo: String,
    pub sha: String,
    pub environment: String,
    pub creator: String,
    pub status: String,
    pub environment_url: Option<String>,
    pub log_url: Option<String>,
}

/// A stand-in for a GitHub App: installation tokens, Check Runs, and git repositories
/// fetched over HTTP with an installation token, as GitHub serves them.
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
            installations: HashMap::from([(
                INSTALLATION_ID,
                MockInstallation {
                    account: "acme".into(),
                    account_type: "Organization".into(),
                    suspended: false,
                    repos: None,
                },
            )]),
            repo_permissions: HashMap::new(),
            reassigned: HashMap::new(),
            down: false,
            slow: std::time::Duration::ZERO,
            broken: None,
            public_repos: std::collections::HashSet::new(),
            hold_repo: None,
            repo_waiting: std::sync::Arc::new(tokio::sync::Notify::new()),
            repo_lookup_started: false,
            tokens: HashMap::new(),
            checks: Vec::new(),
            check_updates: 0,
            permissions: HashMap::new(),
            fail_updates: 0,
            next_token: 0,
            next_check: 1000,
            last_jwt: None,
            pulls: HashMap::new(),
            comments: Vec::new(),
            next_comment: 5000,
            deny_pr_write: false,
            fail_comment_writes: 0,
            comment_creates: 0,
            comment_updates: 0,
            extra_checks: Vec::new(),
            statuses: Vec::new(),
            deployments: Vec::new(),
            fail_external: false,
        }));
        let git_root = Arc::new(tempfile::tempdir().expect("git root"));
        let app = Router::new()
            .route(
                "/app/installations/{id}/access_tokens",
                post(installation_token),
            )
            .route("/app", get(the_app))
            .route("/app/installations/{id}", get(one_installation))
            .route("/users/{login}/installation", get(user_installation))
            .route("/installation/repositories", get(installation_repositories))
            .route("/repos/{owner}/{repo}", get(one_repo))
            .route("/repos/{owner}/{repo}/pulls/{number}", get(one_pull))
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
                "/repos/{owner}/{repo}/commits/{sha}/statuses",
                get(list_statuses),
            )
            .route("/repos/{owner}/{repo}/deployments", get(list_deployments))
            .route(
                "/repos/{owner}/{repo}/deployments/{id}/statuses",
                get(list_deployment_statuses),
            )
            .route(
                "/repos/{owner}/{repo}/check-runs/{id}",
                axum::routing::patch(update_check),
            )
            .route(
                "/repos/{owner}/{repo}/issues/{number}/comments",
                get(list_comments).post(create_comment),
            )
            .route(
                "/repos/{owner}/{repo}/issues/comments/{id}",
                get(one_comment).patch(update_comment),
            )
            .route("/git/{owner}/{repo}/info/refs", get(git_refs))
            .route("/git/{owner}/{repo}/git-upload-pack", post(git_upload_pack))
            .with_state(MockState {
                inner: inner.clone(),
                git_root: git_root.clone(),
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

    /// Where `<owner>/<name>.git` is fetched from.
    pub fn git_base(&self) -> String {
        format!("http://{}/git", self.addr)
    }

    /// Creates a bare GitHub repository with `files` committed on `main`, and `refs/pull/1/head`
    /// pointing at that commit. Returns the commit sha.
    pub fn put_repo(&self, owner: &str, name: &str, files: &[(&str, &str)]) -> String {
        self.put_repo_on(owner, name, "main", files, Some(1))
    }

    /// A repository GitHub lists but nothing fetches: quick to make many of.
    pub fn put_empty_repo(&self, owner: &str, name: &str) {
        let dest = self.git_root.path().join(owner).join(format!("{name}.git"));
        std::fs::create_dir_all(dest).expect("empty repo");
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

    /// A check run from another GitHub App, listed beside Lorx's own.
    pub fn put_external_check(&self, check: ValueCheck) {
        self.inner.lock().unwrap().extra_checks.push(check);
    }

    /// A commit status on a sha.
    pub fn put_status(&self, status: ValueStatus) {
        self.inner.lock().unwrap().statuses.push(status);
    }

    /// A deployment of a sha, with its latest status.
    pub fn put_deployment(&self, deployment: ValueDeployment) {
        self.inner.lock().unwrap().deployments.push(deployment);
    }

    /// Check runs, statuses and deployments answer 403, as a missing App permission does.
    pub fn fail_external_reads(&self, fail: bool) {
        self.inner.lock().unwrap().fail_external = fail;
    }

    /// Successful Check Run updates recorded by the mock.
    pub fn check_updates(&self) -> u64 {
        self.inner.lock().unwrap().check_updates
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

    /// GitHub permission for `login` on one repository, over the one set for all of them.
    pub fn set_repo_permission(&self, login: &str, full_name: &str, permission: &str) {
        self.inner.lock().unwrap().repo_permissions.insert(
            (login.to_ascii_lowercase(), full_name.to_ascii_lowercase()),
            permission.to_owned(),
        );
    }

    /// Installs the App on `account` (`User` or `Organization`), on all its repositories or
    /// only on `repos` (`owner/name`). Installing again under the same id replaces it.
    pub fn install(&self, id: i64, account: &str, account_type: &str, repos: Option<&[&str]>) {
        self.inner.lock().unwrap().installations.insert(
            id,
            MockInstallation {
                account: account.to_owned(),
                account_type: account_type.to_owned(),
                suspended: false,
                repos: repos.map(|r| r.iter().map(|s| (*s).to_owned()).collect()),
            },
        );
    }

    /// Removes the App from the account, as uninstalling does.
    pub fn uninstall(&self, id: i64) {
        self.inner.lock().unwrap().installations.remove(&id);
    }

    pub fn suspend(&self, id: i64, suspended: bool) {
        if let Some(i) = self.inner.lock().unwrap().installations.get_mut(&id) {
            i.suspended = suspended;
        }
    }

    /// Someone renamed their account away from `login` and a different person took the name.
    pub fn reassign_login(&self, login: &str) {
        self.inner
            .lock()
            .unwrap()
            .reassigned
            .insert(login.to_ascii_lowercase(), 999_999_999);
    }

    /// While down, every call this mock covers for installations answers 503.
    pub fn set_down(&self, down: bool) {
        self.inner.lock().unwrap().down = down;
    }

    /// Hold the next repository lookup and answer with the visibility seen when it started.
    pub fn hold_repo_lookup(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.repo_lookup_started = false;
        inner.hold_repo = Some(std::sync::Arc::new(tokio::sync::Notify::new()));
    }

    pub async fn wait_repo_lookup(&self) {
        loop {
            let (started, waiting) = {
                let inner = self.inner.lock().unwrap();
                (inner.repo_lookup_started, inner.repo_waiting.clone())
            };
            if started {
                return;
            }
            let notified = waiting.notified();
            if self.inner.lock().unwrap().repo_lookup_started {
                return;
            }
            notified.await;
        }
    }

    pub fn release_repo_lookup(&self) {
        if let Some(hold) = self.inner.lock().unwrap().hold_repo.take() {
            hold.notify_waiters();
        }
    }

    /// Marks a mock repository public or private. The default is private.
    pub fn set_repo_private(&self, owner: &str, name: &str, private: bool) {
        let key = format!("{owner}/{name}").to_ascii_lowercase();
        let mut inner = self.inner.lock().unwrap();
        if private {
            inner.public_repos.remove(&key);
        } else {
            inner.public_repos.insert(key);
        }
    }

    /// Looking up the installation of this one `owner/name` answers 503.
    pub fn set_broken(&self, full_name: Option<&str>) {
        self.inner.lock().unwrap().broken = full_name.map(str::to_owned);
    }

    /// How long GitHub takes to answer what a person may do in a repository.
    pub fn set_slow(&self, by: std::time::Duration) {
        self.inner.lock().unwrap().slow = by;
    }

    /// Sets a pull request's state (`open` or `closed`) as GitHub would report it now.
    pub fn set_pull_state(&self, owner: &str, name: &str, number: u64, state: &str) {
        self.inner.lock().unwrap().pulls.insert(
            (owner.to_owned(), name.to_owned(), number),
            state.to_owned(),
        );
    }

    /// The next `n` Check Run updates fail, so recovery can be tested.
    pub fn fail_check_updates(&self, n: u32) {
        self.inner.lock().unwrap().fail_updates = n;
    }

    /// Recorded pull request comments, oldest first.
    pub fn comments(&self) -> Vec<RecordedComment> {
        self.inner.lock().unwrap().comments.clone()
    }

    /// How many comments were created (not edited).
    pub fn comment_creates(&self) -> u64 {
        self.inner.lock().unwrap().comment_creates
    }

    /// How many comments were edited in place.
    pub fn comment_updates(&self) -> u64 {
        self.inner.lock().unwrap().comment_updates
    }

    /// GitHub answers 403 on pull request comments, as when the App still has
    /// Pull requests: Read.
    pub fn deny_pr_write(&self, deny: bool) {
        self.inner.lock().unwrap().deny_pr_write = deny;
    }

    /// The next `n` comment creates or edits fail, so recovery can be tested.
    pub fn fail_comment_writes(&self, n: u32) {
        self.inner.lock().unwrap().fail_comment_writes = n;
    }

    /// A comment written by someone other than the Lorx App.
    pub fn put_human_comment(&self, owner: &str, repo: &str, number: u64, body: &str) -> i64 {
        let mut inner = self.inner.lock().unwrap();
        inner.next_comment += 1;
        let id = inner.next_comment;
        inner.comments.push(RecordedComment {
            id,
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            number,
            body: body.to_owned(),
            user: "human".into(),
        });
        id
    }

    /// Removes a comment, as a maintainer deleting it on GitHub.
    pub fn delete_comment(&self, id: i64) {
        self.inner.lock().unwrap().comments.retain(|c| c.id != id);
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
    if inner.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    match inner.installations.get(&id) {
        None => return StatusCode::NOT_FOUND.into_response(),
        Some(i) if i.suspended => return StatusCode::FORBIDDEN.into_response(),
        Some(_) => {}
    }
    inner.next_token += 1;
    let token = format!("ghs_mock{}", inner.next_token);
    inner.tokens.insert(token.clone(), id);
    Json(json!({
        "token": token,
        "expires_at": "2099-01-01T00:00:00Z",
    }))
    .into_response()
}

fn is_jwt(headers: &HeaderMap) -> bool {
    bearer(headers).is_some_and(|t| t.split('.').count() == 3)
}

fn covers(i: &MockInstallation, owner: &str, repo: &str) -> bool {
    i.account.eq_ignore_ascii_case(owner)
        && i.repos.as_ref().is_none_or(|list| {
            list.iter()
                .any(|r| r.eq_ignore_ascii_case(&format!("{owner}/{repo}")))
        })
}

fn installation_json(id: i64, i: &MockInstallation) -> serde_json::Value {
    json!({
        "id": id,
        "account": { "id": github_user_id(&i.account), "login": i.account, "type": i.account_type },
        "suspended_at": i.suspended.then_some("2026-12-31T00:00:00Z"),
    })
}

fn repo_json(owner: &str, name: &str, private: bool) -> serde_json::Value {
    json!({
        "name": name,
        "full_name": format!("{owner}/{name}"),
        "owner": { "login": owner },
        "private": private,
        "archived": false,
        "default_branch": "main",
    })
}

fn repo_is_private(inner: &AppInner, owner: &str, name: &str) -> bool {
    !inner
        .public_repos
        .contains(&format!("{owner}/{name}").to_ascii_lowercase())
}

async fn the_app(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if !is_jwt(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if state.inner.lock().unwrap().down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Json(json!({ "slug": "lorx-test", "html_url": "https://github.example/apps/lorx-test" }))
        .into_response()
}

async fn one_installation(
    State(state): State<MockState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    headers: HeaderMap,
) -> Response {
    if !is_jwt(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let inner = state.inner.lock().unwrap();
    if inner.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    match inner.installations.get(&id) {
        Some(i) => Json(installation_json(id, i)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn user_installation(
    State(state): State<MockState>,
    axum::extract::Path(login): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    if !is_jwt(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let inner = state.inner.lock().unwrap();
    if inner.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let found = inner
        .installations
        .iter()
        .find(|(_, i)| i.account_type == "User" && i.account.eq_ignore_ascii_case(&login));
    match found {
        Some((id, i)) => Json(installation_json(*id, i)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct PageQuery {
    per_page: usize,
    page: usize,
}

async fn installation_repositories(
    State(state): State<MockState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let found = {
        let inner = state.inner.lock().unwrap();
        if inner.down {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        installation_of(&inner, &headers).and_then(|id| inner.installations.get(&id).cloned())
    };
    let Some(i) = found else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut names: Vec<String> = std::fs::read_dir(state.git_root.path().join(&i.account))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    name.strip_suffix(".git").map(str::to_owned)
                })
                .filter(|n| covers(&i, &i.account, n))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let page: Vec<_> = names
        .iter()
        .skip((q.page - 1) * q.per_page)
        .take(q.per_page)
        .map(|n| {
            let private = !state
                .inner
                .lock()
                .unwrap()
                .public_repos
                .contains(&format!("{}/{n}", i.account).to_ascii_lowercase());
            repo_json(&i.account, n, private)
        })
        .collect();
    Json(json!({ "total_count": names.len(), "repositories": page })).into_response()
}

fn has_repo(state: &MockState, owner: &str, repo: &str) -> bool {
    state
        .git_root
        .path()
        .join(owner)
        .join(format!("{repo}.git"))
        .exists()
}

async fn one_repo(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (down, covered, private, hold, waiting) = {
        let inner = state.inner.lock().unwrap();
        let covered = installation_of(&inner, &headers)
            .and_then(|id| inner.installations.get(&id))
            .is_some_and(|i| covers(i, &owner, &repo));
        (
            inner.down,
            covered,
            repo_is_private(&inner, &owner, &repo),
            inner.hold_repo.clone(),
            inner.repo_waiting.clone(),
        )
    };
    if down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if !covered || !has_repo(&state, &owner, &repo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(hold) = hold {
        let notified = hold.notified();
        state.inner.lock().unwrap().repo_lookup_started = true;
        waiting.notify_waiters();
        notified.await;
    }
    Json(repo_json(&owner, &repo, private)).into_response()
}

async fn one_pull(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, number)): axum::extract::Path<(String, String, u64)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if inner.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let state_name = inner
        .pulls
        .get(&(owner.clone(), repo.clone(), number))
        .cloned()
        .unwrap_or_else(|| "open".into());
    Json(json!({ "number": number, "state": state_name })).into_response()
}

async fn repo_installation(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    if !is_jwt(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut inner = state.inner.lock().unwrap();
    inner.last_jwt = bearer(&headers);
    if inner.down || inner.broken.as_deref() == Some(&format!("{owner}/{repo}")) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let id = inner
        .installations
        .iter()
        .find(|(_, i)| covers(i, &owner, &repo))
        .map(|(id, _)| *id);
    match id.filter(|_| has_repo(&state, &owner, &repo)) {
        Some(id) => Json(json!({ "id": id })).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn collaborator_permission(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, username)): axum::extract::Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let slow = state.inner.lock().unwrap().slow;
    tokio::time::sleep(slow).await;
    let inner = state.inner.lock().unwrap();
    if inner.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let login = username.to_ascii_lowercase();
    let full_name = format!("{owner}/{repo}").to_ascii_lowercase();
    let permission = inner
        .repo_permissions
        .get(&(login.clone(), full_name))
        .or_else(|| inner.permissions.get(&login))
        .cloned()
        .unwrap_or_else(|| "admin".into());
    let id = inner
        .reassigned
        .get(&login)
        .copied()
        .unwrap_or_else(|| github_user_id(&login));
    Json(json!({
        "permission": permission,
        "role_name": permission,
        "user": { "login": username, "id": id },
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
    output: Option<CheckOutput>,
}

#[derive(Deserialize)]
struct CheckOutput {
    summary: Option<String>,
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
        summary: body.output.and_then(|o| o.summary),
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
    if inner.fail_external {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut checks: Vec<_> = inner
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
                "details_url": c.details_url,
                "html_url": format!("https://github.example/{owner}/{repo}/runs/{}", c.id),
                "external_id": c.external_id,
                "app": { "id": 42, "slug": "lorx-test", "name": "Lorx CI" },
                "output": { "summary": c.summary },
            })
        })
        .collect();
    checks.extend(
        inner
            .extra_checks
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
                    "details_url": c.details_url,
                    "html_url": c.html_url,
                    "app": { "id": c.app_id, "slug": c.app_slug, "name": c.app_name },
                })
            }),
    );
    Json(json!({ "total_count": checks.len(), "check_runs": checks })).into_response()
}

async fn list_statuses(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, sha)): axum::extract::Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if inner.fail_external {
        return StatusCode::FORBIDDEN.into_response();
    }
    let statuses: Vec<_> = inner
        .statuses
        .iter()
        .filter(|s| s.owner == owner && s.repo == repo && s.sha == sha)
        .map(|s| {
            json!({
                "id": s.id,
                "context": s.context,
                "state": s.state,
                "target_url": s.target_url,
                "description": s.description,
            })
        })
        .collect();
    Json(statuses).into_response()
}

#[derive(Deserialize)]
struct DeployQuery {
    sha: Option<String>,
}

async fn list_deployments(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    Query(q): Query<DeployQuery>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if inner.fail_external {
        return StatusCode::FORBIDDEN.into_response();
    }
    let deployments: Vec<_> = inner
        .deployments
        .iter()
        .filter(|d| d.owner == owner && d.repo == repo)
        .filter(|d| q.sha.as_ref().is_none_or(|s| d.sha == *s))
        .map(|d| {
            json!({
                "id": d.id,
                "sha": d.sha,
                "environment": d.environment,
                "creator": { "login": d.creator },
            })
        })
        .collect();
    Json(deployments).into_response()
}

async fn list_deployment_statuses(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, id)): axum::extract::Path<(String, String, i64)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if inner.fail_external {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(d) = inner
        .deployments
        .iter()
        .find(|d| d.owner == owner && d.repo == repo && d.id == id)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    Json(json!([{
        "id": d.id,
        "state": d.status,
        "environment_url": d.environment_url,
        "log_url": d.log_url,
        "target_url": d.environment_url,
    }]))
    .into_response()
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
        check.status = s.clone();
        if s != "completed" {
            check.conclusion = None;
        }
    }
    if body.conclusion.is_some() {
        check.conclusion = body.conclusion;
    }
    if body.details_url.is_some() {
        check.details_url = body.details_url;
    }
    if let Some(summary) = body.output.and_then(|o| o.summary) {
        check.summary = Some(summary);
    }
    inner.check_updates += 1;
    Json(json!({ "id": id })).into_response()
}

fn comment_denied(inner: &AppInner) -> Option<Response> {
    if inner.deny_pr_write {
        Some(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Resource not accessible by integration" })),
            )
                .into_response(),
        )
    } else {
        None
    }
}

async fn list_comments(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, number)): axum::extract::Path<(String, String, u64)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(denied) = comment_denied(&inner) {
        return denied;
    }
    let comments: Vec<_> = inner
        .comments
        .iter()
        .filter(|c| c.owner == owner && c.repo == repo && c.number == number)
        .map(|c| json!({ "id": c.id, "body": c.body, "user": { "login": c.user } }))
        .collect();
    Json(comments).into_response()
}

#[derive(Deserialize)]
struct CommentBody {
    body: Option<String>,
}

async fn create_comment(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo, number)): axum::extract::Path<(String, String, u64)>,
    headers: HeaderMap,
    Json(body): Json<CommentBody>,
) -> Response {
    let mut inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(denied) = comment_denied(&inner) {
        return denied;
    }
    if inner.fail_comment_writes > 0 {
        inner.fail_comment_writes -= 1;
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    inner.next_comment += 1;
    let id = inner.next_comment;
    inner.comments.push(RecordedComment {
        id,
        owner,
        repo,
        number,
        body: body.body.unwrap_or_default(),
        user: "lorx-test[bot]".into(),
    });
    inner.comment_creates += 1;
    Json(json!({ "id": id })).into_response()
}

async fn one_comment(
    State(state): State<MockState>,
    axum::extract::Path((_owner, _repo, id)): axum::extract::Path<(String, String, i64)>,
    headers: HeaderMap,
) -> Response {
    let inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(denied) = comment_denied(&inner) {
        return denied;
    }
    let Some(comment) = inner.comments.iter().find(|c| c.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    Json(json!({ "id": comment.id, "body": comment.body, "user": { "login": comment.user } }))
        .into_response()
}

async fn update_comment(
    State(state): State<MockState>,
    axum::extract::Path((_owner, _repo, id)): axum::extract::Path<(String, String, i64)>,
    headers: HeaderMap,
    Json(body): Json<CommentBody>,
) -> Response {
    let mut inner = state.inner.lock().unwrap();
    if installation_of(&inner, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(denied) = comment_denied(&inner) {
        return denied;
    }
    if inner.fail_comment_writes > 0 {
        inner.fail_comment_writes -= 1;
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Some(comment) = inner.comments.iter_mut().find(|c| c.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(text) = body.body {
        comment.body = text;
    }
    inner.comment_updates += 1;
    Json(json!({ "id": id })).into_response()
}

/// The installation whose token came the way GitHub's git endpoint takes it: HTTP Basic, user
/// `x-access-token`. Unlike the API, that endpoint refuses `Authorization: Bearer`.
fn git_installation(inner: &AppInner, headers: &HeaderMap) -> Option<i64> {
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, value) = auth.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value)
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let token = decoded.strip_prefix("x-access-token:")?;
    inner.tokens.get(token).copied()
}

/// The bare repository a git request may read, or the answer GitHub gives instead.
fn git_repo(
    state: &MockState,
    headers: &HeaderMap,
    owner: &str,
    repo: &str,
) -> Result<std::path::PathBuf, Box<Response>> {
    let inner = state.inner.lock().unwrap();
    let Some(id) = git_installation(&inner, headers) else {
        return Err(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"GitHub\"")],
            )
                .into_response(),
        ));
    };
    let name = repo.strip_suffix(".git").unwrap_or(repo);
    let covered = inner
        .installations
        .get(&id)
        .is_some_and(|i| !i.suspended && covers(i, owner, name));
    if !covered || !has_repo(state, owner, name) {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    }
    Ok(state
        .git_root
        .path()
        .join(owner)
        .join(format!("{name}.git")))
}

/// Runs `git upload-pack` on `dir` as an HTTP server does, and returns what it wrote.
async fn upload_pack(
    dir: &std::path::Path,
    headers: &HeaderMap,
    advertise: bool,
    body: &[u8],
) -> Vec<u8> {
    use tokio::io::AsyncWriteExt as _;
    let mut c = tokio::process::Command::new("git");
    // GitHub serves any commit asked for by its id.
    c.args(["-c", "uploadpack.allowAnySHA1InWant=true", "upload-pack"])
        .arg("--stateless-rpc");
    if advertise {
        c.arg("--advertise-refs");
    }
    if let Some(v) = headers.get("git-protocol").and_then(|v| v.to_str().ok()) {
        c.env("GIT_PROTOCOL", v);
    }
    let mut child = c
        .arg(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("git upload-pack");
    let mut stdin = child.stdin.take().expect("stdin");
    // upload-pack may finish before reading everything; its output says what happened.
    let _ = stdin.write_all(body).await;
    drop(stdin);
    child.wait_with_output().await.expect("upload-pack").stdout
}

async fn git_refs(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let dir = match git_repo(&state, &headers, &owner, &repo) {
        Ok(dir) => dir,
        Err(answer) => return *answer,
    };
    let mut out = b"001e# service=git-upload-pack\n0000".to_vec();
    out.extend(upload_pack(&dir, &headers, true, &[]).await);
    (
        [(
            header::CONTENT_TYPE,
            "application/x-git-upload-pack-advertisement",
        )],
        out,
    )
        .into_response()
}

async fn git_upload_pack(
    State(state): State<MockState>,
    axum::extract::Path((owner, repo)): axum::extract::Path<(String, String)>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let dir = match git_repo(&state, &headers, &owner, &repo) {
        Ok(dir) => dir,
        Err(answer) => return *answer,
    };
    let out = upload_pack(&dir, &headers, false, &body).await;
    (
        [(header::CONTENT_TYPE, "application/x-git-upload-pack-result")],
        out,
    )
        .into_response()
}
