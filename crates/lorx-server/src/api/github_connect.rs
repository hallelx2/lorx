//! Connect GitHub: install the GitHub App from Lorx, come back to a list of the repositories
//! you administer, and run one on Lorx without typing an installation id.
//!
//! GitHub warns that the `installation_id` it sends back can be spoofed, so it is only a hint.
//! A person is shown an installation when their linked GitHub account owns it, or administers
//! a repository in it, and each repository is checked again when it is linked.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::CookieJar;
use lorx_core::{Actor, Repo, User, Visibility};
use lorx_db::{
    Error as DbError, FlowIntent, GithubInstallation, Identity, NewGithubInstallation,
    NewGithubRepoLink, NewOAuthFlow,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::task::JoinSet;
use utoipa::{IntoParams, ToSchema};

use super::{
    github::{browser_cookie, browser_nonce, to_web},
    github_app::{
        GithubLinkOut, github_identity, github_unreachable, link_out, prove_admin,
        valid_github_name,
    },
    repos::{CREATES_PER_HOUR, load, name_error},
};
use crate::{
    audit,
    auth::{
        context::RequestContext,
        session::CookieSession,
        tokens::{random_token, sha256_hex},
    },
    authz::{Action, Denied, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    github_app::{GithubApp, GithubRepo},
    repos::{self, CreateError, CreateRepo},
    state::AppState,
};

/// The install flow's name in the OAuth flow table, so its states cannot be used to sign in.
const PROVIDER: &str = "github_app";
const PAGE: &str = "/settings/integrations/github";
/// Installing can mean asking an organisation's settings page questions, so it gets longer
/// than a sign-in.
const FLOW_TTL_SECS: i64 = 3600;
const PER_PAGE: u32 = 30;
/// GitHub is asked about this many repositories at a time.
const CHECKS_AT_ONCE: usize = 8;
/// How long the return from GitHub waits for the proof before it sends the person on. The proof
/// itself goes on, so a large organisation is ready a moment later.
const PROOF_WAIT: Duration = Duration::from_secs(15);
/// How many repositories the return from GitHub looks through for one the person administers.
const PROOF_PAGES: u32 = 3;
const PROOF_PER_PAGE: u32 = 100;

fn app_of(state: &AppState) -> ApiResult<Arc<GithubApp>> {
    state
        .github_app
        .clone()
        .ok_or_else(|| ApiError::not_found("GitHub App CI is not set up on this server."))
}

fn signed_in(principal: &Principal) -> ApiResult<User> {
    principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)
}

/// The page, still about the Lorx repository the person started from.
fn page_with(state: &AppState, into: Option<&str>, key: &str, value: &str) -> Response {
    let mut params = vec![(key, value)];
    params.extend(into.map(|n| ("into", n)));
    to_web(state, PAGE, &params)
}

fn not_linked() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "github_not_linked",
        "Link your GitHub account first.",
    )
}

fn owns(identity: &Identity, installation: &NewGithubInstallation) -> bool {
    installation.account_type == "User"
        && installation.account_id.to_string() == identity.provider_user_id
}

/// Those of `repos` the person administers on GitHub, in the same order.
async fn administered(
    state: &AppState,
    app: &Arc<GithubApp>,
    identity: &Identity,
    installation_id: i64,
    repos: Vec<GithubRepo>,
) -> anyhow::Result<Vec<GithubRepo>> {
    let mut kept = BTreeMap::new();
    let mut waiting = repos.into_iter().enumerate();
    let mut checks = JoinSet::new();
    loop {
        while checks.len() < CHECKS_AT_ONCE
            && let Some((at, repo)) = waiting.next()
        {
            let (app, http, identity) = (app.clone(), state.http.clone(), identity.clone());
            checks.spawn(async move {
                let admin = app
                    .is_admin(&http, installation_id, &repo.owner, &repo.name, &identity)
                    .await?;
                anyhow::Ok(admin.then_some((at, repo)))
            });
        }
        match checks.join_next().await {
            None => return Ok(kept.into_values().collect()),
            Some(done) => {
                if let Some((at, repo)) = done?? {
                    kept.insert(at, repo);
                }
            }
        }
    }
}

/// Whether the person's own GitHub account reaches this installation, recording it when so.
async fn prove(
    state: &AppState,
    app: &Arc<GithubApp>,
    user: &User,
    identity: &Identity,
    installation_id: i64,
) -> anyhow::Result<bool> {
    let Some(found) = app.installation(&state.http, installation_id).await? else {
        return Ok(false);
    };
    let mut reached = owns(identity, &found);
    if !reached && found.suspended_at.is_none() {
        for page in 1..=PROOF_PAGES {
            let (repos, total) = app
                .installation_repos(&state.http, installation_id, page, PROOF_PER_PAGE)
                .await?;
            let last = u64::from(page * PROOF_PER_PAGE) >= total;
            for some in repos.chunks(CHECKS_AT_ONCE) {
                if !administered(state, app, identity, installation_id, some.to_vec())
                    .await?
                    .is_empty()
                {
                    reached = true;
                    break;
                }
            }
            if reached || last {
                break;
            }
        }
    }
    if reached {
        state.store.put_github_installation(&found).await?;
        state
            .store
            .prove_github_installation(&user.id, installation_id)
            .await?;
    }
    Ok(reached)
}

#[derive(Deserialize, IntoParams)]
pub struct ConnectQuery {
    /// The name of a Lorx repository of yours to connect. It is handed back to the page.
    pub into: Option<String>,
}

/// Sends the browser to GitHub to install the App, or to change what it can read.
#[utoipa::path(
    operation_id = "github_connect_start",
    get,
    path = "/github/connect/start",
    tag = "github",
    params(ConnectQuery),
    responses(
        (status = 303, description = "To GitHub, or back to the app with `?error=`"),
        (status = 401, body = ErrorBody),
        (status = 404, description = "Not set up", body = ErrorBody)
    )
)]
pub async fn start(
    State(state): State<AppState>,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<ConnectQuery>,
) -> ApiResult<(CookieJar, Response)> {
    let app = app_of(&state)?;
    let into = q.into.as_deref().filter(|n| name_error(n).is_none());
    let refused = |code: &str| page_with(&state, into, "error", code);
    let Some(me) = current else {
        return Err(ApiError::unauthenticated());
    };
    // This is a page the browser goes to, so a refusal goes back to the app, not to JSON.
    let pressed = state.limits.hit(
        &format!("github:connect:{}", me.user.id),
        30,
        Duration::from_secs(600),
    );
    if pressed.is_err() {
        return Ok((jar, refused("github_too_many")));
    }
    if github_identity(&state, &me.user.id).await?.is_none() {
        return Ok((jar, refused("github_not_linked")));
    }
    let page = match app.page(&state.http).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = %e, "reading the GitHub App's page failed");
            return Ok((jar, refused("github_unreachable")));
        }
    };
    let mut url =
        reqwest::Url::parse(&format!("{page}/installations/new")).map_err(ApiError::internal)?;
    let state_token = random_token();
    let nonce = browser_nonce(&state, &jar).unwrap_or_else(random_token);
    state
        .store
        .create_oauth_flow(NewOAuthFlow {
            provider: PROVIDER,
            state_hash: &sha256_hex(&state_token),
            browser_hash: &sha256_hex(&nonce),
            intent: FlowIntent::Install,
            user_id: Some(&me.user.id),
            session_id: Some(&me.session.id),
            return_to: into.unwrap_or(""),
            code_verifier: "",
            oidc_nonce: None,
            ttl: chrono::Duration::seconds(FLOW_TTL_SECS),
        })
        .await?;
    url.query_pairs_mut().append_pair("state", &state_token);
    let mut cookie = browser_cookie(&state, nonce);
    cookie.set_max_age(cookie::time::Duration::seconds(FLOW_TTL_SECS));
    Ok((jar.add(cookie), Redirect::to(url.as_str()).into_response()))
}

#[derive(Deserialize, IntoParams)]
pub struct InstalledQuery {
    pub state: Option<String>,
    pub installation_id: Option<String>,
    /// `install`, `update`, or `request` when an organisation owner must approve it.
    pub setup_action: Option<String>,
}

/// Where GitHub sends the browser after the App is installed (its Setup URL).
#[utoipa::path(
    operation_id = "github_connect_callback",
    get,
    path = "/github/connect/callback",
    tag = "github",
    params(InstalledQuery),
    responses((status = 303, description = "Into the web app, with `?error=` on failure"))
)]
pub async fn callback(
    State(state): State<AppState>,
    ctx: RequestContext,
    CookieSession(current): CookieSession,
    jar: CookieJar,
    Query(q): Query<InstalledQuery>,
) -> ApiResult<Response> {
    let app = app_of(&state)?;
    // Someone who changed the App on GitHub's own pages comes back without a state. The id
    // they carry is ignored; the page shows what they already proved.
    let Some(token) = q.state.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(to_web(&state, PAGE, &[]));
    };
    let flow = match browser_nonce(&state, &jar) {
        Some(nonce) => {
            state
                .store
                .claim_oauth_flow(PROVIDER, &sha256_hex(token), &sha256_hex(&nonce))
                .await?
        }
        None => None,
    };
    // The session that started this must still be the one in this browser.
    let me = match (&flow, current) {
        (Some(f), Some(c))
            if f.session_id.as_deref() == Some(&c.session.id)
                && f.user_id.as_deref() == Some(&c.user.id)
                && c.user.disabled_at.is_none() =>
        {
            c.user
        }
        _ => return Ok(to_web(&state, PAGE, &[("error", "github_state")])),
    };
    let into = flow.map(|f| f.return_to).filter(|n| !n.is_empty());
    let back = |key: &str, value: &str| page_with(&state, into.as_deref(), key, value);
    if q.setup_action.as_deref() == Some("request") {
        return Ok(back("requested", "1"));
    }
    let Some(identity) = github_identity(&state, &me.id).await? else {
        return Ok(back("error", "github_not_linked"));
    };
    let id = q
        .installation_id
        .as_deref()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|id| *id > 0);
    let (key, value) = match id {
        Some(id) => {
            // Its own task: the request's time limit must not cut short a state already used.
            let (st, me) = (state.clone(), me.clone());
            let work = tokio::spawn(async move {
                let proven = prove(&st, &app, &me, &identity, id).await;
                if let Err(e) = &proven {
                    tracing::warn!(error = %e, "checking a GitHub installation failed");
                }
                proven
            });
            let wait = PROOF_WAIT.min(Duration::from_millis(state.config.request_timeout_ms / 2));
            match tokio::time::timeout(wait, work).await {
                Err(_) => ("checking", "1".to_owned()),
                Ok(Ok(Ok(true))) => ("installation", id.to_string()),
                Ok(Ok(Ok(false))) => ("error", "github_no_access".to_owned()),
                Ok(_) => ("error", "github_unreachable".to_owned()),
            }
        }
        None => ("error", "github_no_access".to_owned()),
    };
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: me.id.clone() },
        "github.connect",
        Some(&me.id),
        json!({ "installation_id": id, "result": match key { "error" => value.as_str(), "checking" => "checking", _ => "connected" } }),
    )
    .await;
    Ok(back(key, &value))
}

#[derive(Serialize, ToSchema)]
pub struct GithubInstallationOut {
    pub installation_id: i64,
    /// The GitHub user or organisation it is installed on.
    pub account: String,
    /// `User` or `Organization`.
    pub account_type: String,
    pub suspended: bool,
}

fn installation_out(i: GithubInstallation) -> GithubInstallationOut {
    GithubInstallationOut {
        installation_id: i.installation_id,
        account: i.account_login,
        account_type: i.account_type,
        suspended: i.suspended_at.is_some(),
    }
}

#[derive(Serialize, ToSchema)]
pub struct GithubInstallations {
    /// The login of the GitHub account linked to yours. Connecting needs one.
    pub github_login: Option<String>,
    pub items: Vec<GithubInstallationOut>,
}

/// Where the GitHub App is installed, among the accounts you showed you can reach.
#[utoipa::path(
    operation_id = "github_installations",
    get,
    path = "/github/installations",
    tag = "github",
    responses(
        (status = 200, body = GithubInstallations),
        (status = 401, body = ErrorBody),
        (status = 404, description = "Not set up", body = ErrorBody)
    )
)]
pub async fn installations(
    State(state): State<AppState>,
    principal: Principal,
) -> ApiResult<Json<GithubInstallations>> {
    let app = app_of(&state)?;
    let me = signed_in(&principal)?;
    permit(&principal, Action::CreateRepo, &Resource::Account(&me.id))
        .map_err(|d| d.into_error("GitHub installations"))?;
    let Some(identity) = github_identity(&state, &me.id).await? else {
        return Ok(Json(GithubInstallations {
            github_login: None,
            items: Vec::new(),
        }));
    };
    // The one on their own account needs no return from GitHub to be found. When GitHub does
    // not answer, what is stored is still right to show.
    // Past the limit it is not asked, for the same reason.
    let asked = state.limits.hit(
        &format!("github:installations:{}", me.id),
        60,
        Duration::from_secs(600),
    );
    let found = match asked {
        Ok(_) => {
            app.installation_for_user(&state.http, &identity.login)
                .await
        }
        Err(_) => Ok(None),
    };
    match found {
        Ok(Some(found)) if owns(&identity, &found) => {
            state.store.put_github_installation(&found).await?;
            state
                .store
                .prove_github_installation(&me.id, found.installation_id)
                .await?;
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "looking up a person's GitHub installation failed"),
    }
    Ok(Json(GithubInstallations {
        items: state
            .store
            .github_installations_of(&me.id)
            .await?
            .into_iter()
            .map(installation_out)
            .collect(),
        github_login: Some(identity.login),
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct GithubReposQuery {
    /// From 1.
    pub page: Option<u32>,
}

#[derive(Serialize, ToSchema)]
pub struct GithubRepoOut {
    pub owner: String,
    pub name: String,
    pub full_name: String,
    pub private: bool,
    pub archived: bool,
    /// `owner/name` of your Lorx repository that runs it, if one does.
    pub lorx_repo: Option<String>,
    /// Another Lorx repository already runs it: someone else's, or `deleted_repo`.
    pub taken: bool,
    /// `owner/name` of a repository of yours that you deleted and that still holds the link,
    /// until it is restored and unlinked, or gone for good.
    pub deleted_repo: Option<String>,
    /// The link is paused in your Lorx repository's settings, so nothing runs.
    pub paused: bool,
    pub access_lost: bool,
}

#[derive(Serialize, ToSchema)]
pub struct GithubRepoList {
    pub items: Vec<GithubRepoOut>,
    /// The page to ask for next. A page can be empty and still have a next one, because
    /// repositories you do not administer are left out.
    pub next_page: Option<u32>,
}

/// The repositories in an installation that you administer on GitHub.
#[utoipa::path(
    operation_id = "github_installation_repos",
    get,
    path = "/github/installations/{installation_id}/repos",
    tag = "github",
    params(("installation_id" = i64, Path), GithubReposQuery),
    responses(
        (status = 200, body = GithubRepoList),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`github_not_linked` or `github_suspended`", body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 502, description = "`github_unreachable`", body = ErrorBody)
    )
)]
pub async fn installation_repos(
    State(state): State<AppState>,
    principal: Principal,
    Path(installation_id): Path<i64>,
    Query(q): Query<GithubReposQuery>,
) -> ApiResult<Json<GithubRepoList>> {
    let app = app_of(&state)?;
    let me = signed_in(&principal)?;
    permit(&principal, Action::CreateRepo, &Resource::Account(&me.id))
        .map_err(|d| d.into_error("GitHub installations"))?;
    let identity = github_identity(&state, &me.id)
        .await?
        .ok_or_else(not_linked)?;
    let installation = state
        .store
        .github_installation_of(&me.id, installation_id)
        .await?
        .ok_or_else(|| ApiError::not_found("GitHub installation not found."))?;
    if installation.suspended_at.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "github_suspended",
            "Lorx is suspended on that GitHub account. Unsuspend it on GitHub first.",
        ));
    }
    state
        .limits
        .hit(
            &format!("github:repos:{}", me.id),
            120,
            Duration::from_secs(600),
        )
        .map_err(ApiError::rate_limited)?;
    let page = q.page.unwrap_or(1).max(1);
    let (found, total) = app
        .installation_repos(&state.http, installation_id, page, PER_PAGE)
        .await
        .map_err(github_unreachable)?;
    let mine = administered(&state, &app, &identity, installation_id, found)
        .await
        .map_err(github_unreachable)?;
    let mut items = Vec::with_capacity(mine.len());
    for r in mine {
        let link = state.store.github_link_by_github(&r.owner, &r.name).await?;
        let repo = match &link {
            Some(l) => state.store.repo_by_id(&l.repo_id).await?,
            None => None,
        };
        let (deleted_repo, lorx_repo) = match repo.filter(|x| x.owner_id == me.id) {
            Some(x) => {
                let name = format!("{}/{}", x.owner_username, x.name);
                if x.deleted_at.is_some() {
                    (Some(name), None)
                } else {
                    (None, Some(name))
                }
            }
            None => (None, None),
        };
        items.push(GithubRepoOut {
            full_name: format!("{}/{}", r.owner, r.name),
            taken: link.is_some() && lorx_repo.is_none(),
            paused: lorx_repo.is_some() && link.as_ref().is_some_and(|l| !l.enabled),
            access_lost: link.is_some_and(|l| l.access_lost_at.is_some()),
            lorx_repo,
            deleted_repo,
            owner: r.owner,
            name: r.name,
            private: r.private,
            archived: r.archived,
        });
    }
    Ok(Json(GithubRepoList {
        items,
        next_page: (u64::from(page) * u64::from(PER_PAGE) < total).then_some(page + 1),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct RunOnLorxRequest {
    pub installation_id: i64,
    /// GitHub owner.
    pub owner: String,
    /// GitHub repository name.
    pub name: String,
    /// The name of a Lorx repository of yours to use. Without it one is created under the
    /// GitHub repository's name, with the same visibility.
    pub into: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct RunOnLorxOut {
    /// The Lorx repository, as `owner/name`.
    pub repo: String,
    /// Whether it was created now.
    pub created: bool,
    pub link: GithubLinkOut,
}

fn taken() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "github_repo_taken",
        "That GitHub repository is already linked to another Lorx repository.",
    )
}

/// Runs a GitHub repository's CI on Lorx: creates or uses a Lorx repository and links the two.
/// Doing it again gives the same answer.
#[utoipa::path(
    operation_id = "github_run_on_lorx",
    post,
    path = "/github/repos",
    tag = "github",
    request_body = RunOnLorxRequest,
    responses(
        (status = 200, body = RunOnLorxOut),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`github_not_linked`, `github_repo_taken`, `name_taken` or `already_linked`", body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 502, description = "`github_unreachable`", body = ErrorBody)
    )
)]
pub async fn run_on_lorx(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Json(req): Json<RunOnLorxRequest>,
) -> ApiResult<Json<RunOnLorxOut>> {
    let app = app_of(&state)?;
    let me = signed_in(&principal)?;
    permit(&principal, Action::CreateRepo, &Resource::Account(&me.id))
        .map_err(|d| d.into_error("that owner"))?;
    if !valid_github_name(&req.owner) || !valid_github_name(&req.name) {
        return Err(ApiError::field("name", "Use a GitHub owner and name."));
    }
    let identity = github_identity(&state, &me.id)
        .await?
        .ok_or_else(not_linked)?;
    state
        .limits
        .hit(
            &format!("repos:create:{}", me.id),
            CREATES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    prove_admin(
        &state,
        &app,
        &identity,
        req.installation_id,
        &req.owner,
        &req.name,
    )
    .await?;
    let gh = app
        .repo(&state.http, req.installation_id, &req.owner, &req.name)
        .await
        .map_err(github_unreachable)?
        .ok_or_else(|| ApiError::field("name", "GitHub does not show that repository."))?;

    let (repo, created) = match linked_repo(&state, &me, &gh).await? {
        Some(repo) => (repo, false),
        None => match req.into.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => (existing(&state, &principal, &me, name, &gh).await?, false),
            None => create(&state, &ctx, &me, &gh).await?,
        },
    };
    // Being allowed to create repositories is not being allowed to change this one.
    if !created {
        permit(&principal, Action::Admin, &Resource::Repo(&repo)).map_err(|d| match d {
            Denied::NotFound => ApiError::not_found("Repository not found."),
            d => d.into_error("this repository"),
        })?;
    }
    // Hide an existing public repository before the new link is stored, so a private
    // GitHub repository is not readable while the link is being written.
    let previous = repo.visibility;
    // Hold the visibility lock across the hide and the link write, so a copy of the old
    // link cannot make the repository public again before the replacement is stored.
    let lock = state.visibility_lock(&repo.id).await;
    let guard = lock.lock().await;
    if !created {
        crate::github_app::write_private(&state, &repo.id)
            .await
            .map_err(ApiError::internal)?;
    }
    let linked = state
        .store
        .connect_github_repo(NewGithubRepoLink {
            repo_id: &repo.id,
            github_owner: &gh.owner,
            github_name: &gh.name,
            installation_id: req.installation_id,
            enabled: true,
        })
        .await;
    let link = match linked {
        Ok(link) => link,
        Err(e) => {
            drop(guard);
            // Someone else linked it first: do not leave an empty repository behind.
            if created {
                state.store.discard_unlinked_repo(&repo.id).await?;
            } else {
                restore_after_failed_link(&state, &repo.id, previous).await?;
            }
            return Err(match e {
                DbError::GithubRepoTaken => taken(),
                DbError::RepoAlreadyLinked => already_linked(&repo.name, &gh),
                DbError::RepoGone => ApiError::not_found("Repository not found."),
                e => e.into(),
            });
        }
    };
    drop(guard);
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: me.id.clone() },
        "github.link",
        Some(&repo.id),
        json!({
            "repo": repo.id,
            "github": format!("{}/{}", gh.owner, gh.name),
            "installation_id": req.installation_id,
            "created": created,
        }),
    )
    .await;
    if let Some(app) = state.github_app.as_ref() {
        crate::github_app::hide_repo(&state, &repo.id)
            .await
            .map_err(ApiError::internal)?;
        match state.store.github_link_by_repo(&repo.id).await {
            Ok(Some(link)) => {
                if let Err(e) = crate::github_app::copy_visibility(&state, app, &link).await {
                    return Err(ApiError::internal(e));
                }
            }
            Ok(None) => {
                // Unlinked while this request was finishing. Do not leave it private only
                // because this request hid it.
                restore_after_failed_link(&state, &repo.id, previous).await?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Json(RunOnLorxOut {
        repo: format!("{}/{}", repo.owner_username, repo.name),
        created,
        link: link_out(link),
    }))
}

/// Puts back the visibility this request hid, when the link it was writing is not stored.
async fn restore_after_failed_link(
    state: &AppState,
    repo_id: &str,
    previous: Visibility,
) -> ApiResult<()> {
    if let Some(app) = state.github_app.as_ref()
        && let Some(link) = state.store.github_link_by_repo(repo_id).await?
    {
        if let Err(e) = crate::github_app::copy_visibility(state, app, &link).await {
            tracing::warn!(error = %e, repo = %repo_id, "restoring visibility after a failed link failed");
        }
        return Ok(());
    }
    let lock = state.visibility_lock(repo_id).await;
    let _guard = lock.lock().await;
    if state.store.github_link_by_repo(repo_id).await?.is_none() {
        state.store.set_repo_visibility(repo_id, previous).await?;
        state.clear_visibility_unconfirmed(repo_id);
    }
    Ok(())
}

/// The person's own repository already linked to `gh`. An error when it is someone else's.
async fn linked_repo(state: &AppState, me: &User, gh: &GithubRepo) -> ApiResult<Option<Repo>> {
    let Some(link) = state
        .store
        .github_link_by_github(&gh.owner, &gh.name)
        .await?
    else {
        return Ok(None);
    };
    match state.store.repo_by_id(&link.repo_id).await? {
        Some(r) if r.owner_id == me.id && r.deleted_at.is_none() => Ok(Some(r)),
        Some(r) if r.owner_id == me.id => Err(ApiError::new(
            StatusCode::CONFLICT,
            "github_repo_taken",
            format!(
                "Your deleted repository {} still holds this link. Restore it to use it again.",
                r.name
            ),
        )),
        _ => Err(taken()),
    }
}

/// The repository the person chose, unless it already runs a different GitHub repository.
async fn existing(
    state: &AppState,
    principal: &Principal,
    me: &User,
    name: &str,
    gh: &GithubRepo,
) -> ApiResult<Repo> {
    let repo = load(state, principal, &me.username, name, Action::Admin).await?;
    if repo.deleted_at.is_some() {
        return Err(ApiError::not_found("Repository not found."));
    }
    if state.store.github_link_by_repo(&repo.id).await?.is_some() {
        return Err(already_linked(&repo.name, gh));
    }
    Ok(repo)
}

fn already_linked(name: &str, gh: &GithubRepo) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "already_linked",
        format!(
            "{name} already runs another GitHub repository. Unlink it there first, or use another repository for {}/{}.",
            gh.owner, gh.name
        ),
    )
}

async fn create(
    state: &AppState,
    ctx: &RequestContext,
    me: &User,
    gh: &GithubRepo,
) -> ApiResult<(Repo, bool)> {
    if let Some(m) = name_error(&gh.name) {
        return Err(ApiError::field("name", m));
    }
    let branch = if git::valid_branch_name(&gh.default_branch).await {
        gh.default_branch.as_str()
    } else {
        "main"
    };
    let made = repos::create(
        state,
        CreateRepo {
            owner: me,
            name: &gh.name,
            description: "",
            visibility: if gh.private {
                Visibility::Private
            } else {
                Visibility::Public
            },
            default_branch: branch,
            init_readme: false,
        },
    )
    .await;
    let repo = match made {
        Ok(repo) => repo,
        Err(CreateError::NameTaken) => {
            // Pressed twice: the other request may have linked it by now.
            return match linked_repo(state, me, gh).await? {
                Some(repo) => Ok((repo, false)),
                None => Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "name_taken",
                    format!("You already have a Lorx repository named {}.", gh.name),
                )),
            };
        }
        Err(CreateError::Db(e)) => return Err(e.into()),
        Err(CreateError::Git(e)) => return Err(ApiError::internal(e)),
    };
    audit::record_after(
        state,
        ctx,
        Actor::User { id: me.id.clone() },
        "repo.create",
        Some(&me.id),
        json!({ "repo": repo.id, "full_name": format!("{}/{}", repo.owner_username, repo.name), "visibility": repo.visibility.as_str(), "from": "github" }),
    )
    .await;
    Ok((repo, true))
}
