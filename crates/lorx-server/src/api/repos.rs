//! Repositories: create, read, list, delete (soft, restorable) and restore (HAL-1433).
//!
//! Every handler asks [`permit`] and nothing else. A private repository is 404 to anyone who
//! cannot see it, whether they read, write or delete.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, Repo, Visibility};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use crate::{
    audit,
    auth::{context::RequestContext, step_up},
    authz::{self, Action, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    repos::{self, CreateError, CreateRepo},
    state::AppState,
};

pub(crate) const CREATES_PER_HOUR: u32 = 60;

#[derive(Serialize, ToSchema)]
pub struct RepoOwner {
    pub id: String,
    pub username: String,
}

#[derive(Serialize, ToSchema)]
pub struct CloneUrls {
    /// `https://<host>/{owner}/{repo}.git`
    pub https: String,
    /// `git@<host>:{owner}/{repo}.git`, or `ssh://git@<host>:<port>/{owner}/{repo}.git` off
    /// port 22. Absent when the server does not serve git over SSH.
    pub ssh: Option<String>,
}

/// Where people clone from over SSH, if the server serves it.
pub fn ssh_clone_url(state: &AppState, full_name: &str) -> Option<String> {
    let listen = state.config.ssh.listen?;
    let host = match &state.config.ssh.public_host {
        Some(h) => h.clone(),
        // The public URL's host, parsed as a URL: an IPv6 literal keeps its brackets.
        None => reqwest::Url::parse(&state.config.public_base())
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "localhost".into()),
    };
    let port = state
        .config
        .ssh
        .public_port
        .or_else(|| state.ssh_addr.get().map(|a| a.port()))
        .unwrap_or(listen.port());
    // The short form cannot carry an IPv6 literal unambiguously; the URL form can.
    Some(if port == 22 && !host.starts_with('[') {
        format!("git@{host}:{full_name}.git")
    } else {
        format!("ssh://git@{host}:{port}/{full_name}.git")
    })
}

#[derive(Serialize, ToSchema)]
pub struct RepoViewer {
    /// What you may do: `read`, `push`, `admin`.
    pub can: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct RepoOut {
    pub id: String,
    pub owner: RepoOwner,
    pub name: String,
    /// `owner/name`
    pub full_name: String,
    pub description: String,
    /// `public` or `private`
    pub visibility: String,
    pub default_branch: String,
    /// True until something is pushed.
    pub empty: bool,
    pub clone_urls: CloneUrls,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Set when deleted; restorable until `restorable_until`.
    pub deleted_at: Option<DateTime<Utc>>,
    pub restorable_until: Option<DateTime<Utc>>,
    pub viewer: RepoViewer,
}

async fn repo_out(state: &AppState, principal: &Principal, r: Repo) -> RepoOut {
    let empty = !git::has_refs(&state.data.repo(&r.id))
        .await
        .unwrap_or(false);
    let full_name = format!("{}/{}", r.owner_username, r.name);
    RepoOut {
        viewer: RepoViewer {
            can: authz::capabilities(principal, &r)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        },
        clone_urls: CloneUrls {
            https: format!("{}/{full_name}.git", state.config.public_base()),
            ssh: ssh_clone_url(state, &full_name),
        },
        id: r.id,
        owner: RepoOwner {
            id: r.owner_id,
            username: r.owner_username,
        },
        name: r.name,
        full_name,
        description: r.description,
        visibility: r.visibility.as_str().to_owned(),
        default_branch: r.default_branch,
        empty,
        created_at: r.created_at,
        updated_at: r.updated_at,
        deleted_at: r.deleted_at,
        restorable_until: r.purge_after,
    }
}

/// 1 to 100 of letters, digits, `.`, `-` and `_`; not `.` or `..`; not ending in `.git`.
pub(crate) fn name_error(name: &str) -> Option<&'static str> {
    let ok = (1..=100).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && name != "."
        && name != ".."
        && !name.to_ascii_lowercase().ends_with(".git");
    (!ok).then_some(
        "Use 1 to 100 letters, digits, '.', '-' or '_' (not '.', '..', or ending in '.git').",
    )
}

/// The one answer for a repository that does not exist or that you may not see: built in one
/// place so the two can never differ, not even in wording.
fn repo_not_found() -> ApiError {
    ApiError::not_found("Repository not found.")
}

/// Loads a repository and checks `action` on it; unknown and invisible look the same.
pub(crate) async fn load(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
    action: Action,
) -> ApiResult<Repo> {
    let mut repo = state
        .store
        .repo_by_slug(owner, name)
        .await?
        .ok_or_else(repo_not_found)?;
    state.conceal_unconfirmed(&mut repo);
    permit(principal, action, &Resource::Repo(&repo)).map_err(|d| match d {
        authz::Denied::NotFound => repo_not_found(),
        d => d.into_error("this repository"),
    })?;
    Ok(repo)
}

#[derive(Deserialize, ToSchema)]
pub struct NewRepoRequest {
    /// The account to create it under; you by default. Organisations arrive in Step 1c.
    pub owner: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `public` or `private`
    pub visibility: String,
    /// `main` by default.
    pub default_branch: Option<String>,
    /// Start with a README.md commit on the default branch.
    #[serde(default)]
    pub init_readme: bool,
}

/// Creates a repository. It can be pushed to at once.
#[utoipa::path(
    operation_id = "repos_create",
    post,
    path = "/repos",
    tag = "repos",
    request_body = NewRepoRequest,
    responses(
        (status = 201, body = RepoOut),
        (status = 401, body = ErrorBody),
        (status = 403, description = "You cannot create repositories under that owner", body = ErrorBody),
        (status = 409, description = "`conflict`: the owner already has a repository with that name", body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Json(req): Json<NewRepoRequest>,
) -> ApiResult<(StatusCode, Json<RepoOut>)> {
    let Some(me) = principal.user().cloned() else {
        return Err(ApiError::unauthenticated());
    };
    let owner = match req
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|o| !o.is_empty())
    {
        None => me.clone(),
        Some(o) if o.eq_ignore_ascii_case(&me.username) => me.clone(),
        Some(o) => state
            .store
            .user_by_username(o)
            .await?
            .ok_or_else(|| ApiError::not_found("No such owner."))?,
    };
    // Every path asks, including creating under yourself: a token may not create repositories.
    permit(
        &principal,
        Action::CreateRepo,
        &Resource::Account(&owner.id),
    )
    .map_err(|d| d.into_error("that owner"))?;
    state
        .limits
        .hit(
            &format!("repos:create:{}", me.id),
            CREATES_PER_HOUR,
            Duration::from_secs(3600),
        )
        .map_err(ApiError::rate_limited)?;
    let mut fields = BTreeMap::new();
    let name = req.name.trim();
    if let Some(m) = name_error(name) {
        fields.insert("name".into(), m.into());
    }
    let visibility = Visibility::parse(&req.visibility);
    if visibility.is_none() {
        fields.insert("visibility".into(), "Choose public or private.".into());
    }
    let description = req.description.trim();
    if description.chars().count() > 350 {
        fields.insert("description".into(), "Keep it under 350 characters.".into());
    }
    let branch = req
        .default_branch
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .unwrap_or("main");
    if !git::valid_branch_name(branch).await {
        fields.insert(
            "default_branch".into(),
            "That is not a valid branch name.".into(),
        );
    }
    if !fields.is_empty() {
        return Err(ApiError::validation(fields));
    }

    let repo = repos::create(
        &state,
        CreateRepo {
            owner: &owner,
            name,
            description,
            visibility: visibility.expect("validated"),
            default_branch: branch,
            init_readme: req.init_readme,
        },
    )
    .await
    .map_err(|e| match e {
        CreateError::NameTaken => ApiError::new(
            StatusCode::CONFLICT,
            "conflict",
            "You already have a repository with that name.",
        ),
        CreateError::Db(e) => e.into(),
        CreateError::Git(e) => ApiError::internal(e),
    })?;
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: me.id.clone() },
        "repo.create",
        Some(&owner.id),
        json!({ "repo": repo.id, "full_name": format!("{}/{}", repo.owner_username, repo.name), "visibility": repo.visibility.as_str() }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(repo_out(&state, &principal, repo).await),
    ))
}

/// A repository. Private ones are 404 unless you can see them; deleted ones only to their
/// owner, with `deleted_at` set.
#[utoipa::path(
    operation_id = "repos_get",
    get,
    path = "/repos/{owner}/{repo}",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = RepoOut), (status = 401, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub async fn get(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<RepoOut>> {
    let repo = load(&state, &principal, &owner, &name, Action::View).await?;
    Ok(Json(repo_out(&state, &principal, repo).await))
}

#[derive(Deserialize, IntoParams)]
pub struct RepoPage {
    /// The `next_cursor` of the previous page.
    pub cursor: Option<String>,
    /// Up to 100; 30 by default.
    pub limit: Option<u64>,
}

#[derive(Serialize, ToSchema)]
pub struct RepoList {
    pub items: Vec<RepoOut>,
    pub next_cursor: Option<String>,
}

/// An account's repositories, newest first: public ones, plus private ones when they are yours.
#[utoipa::path(
    get,
    path = "/users/{username}/repos",
    tag = "repos",
    params(("username" = String, Path), RepoPage),
    responses((status = 200, body = RepoList), (status = 404, body = ErrorBody))
)]
pub async fn list_for_user(
    State(state): State<AppState>,
    principal: Principal,
    Path(username): Path<String>,
    Query(page): Query<RepoPage>,
) -> ApiResult<Json<RepoList>> {
    let owner = state.store.user_by_username(&username).await?;
    let owner = owner.ok_or_else(|| ApiError::not_found("No such user."))?;
    let limit = page.limit.unwrap_or(30).clamp(1, 100);
    let mine = principal.user().is_some_and(|u| u.id == owner.id);
    // Rows are filtered by the same rule as a single read, and the cursor handed out is always
    // the id of a row the caller was shown, so a hidden repository can never surface as a
    // cursor. Filtering may skip rows, so fetch until the page is full or the rows run out.
    let mut shown: Vec<Repo> = Vec::with_capacity(limit as usize + 1);
    let mut scan = page.cursor.clone();
    loop {
        let rows = state
            .store
            .repos_of_owner(&owner.id, mine, scan.as_deref(), limit + 1)
            .await?;
        let exhausted = (rows.len() as u64) <= limit;
        scan = rows.last().map(|r| r.id.clone());
        shown.extend(rows.into_iter().filter_map(|mut repo| {
            state.conceal_unconfirmed(&mut repo);
            permit(&principal, Action::View, &Resource::Repo(&repo))
                .is_ok()
                .then_some(repo)
        }));
        if shown.len() as u64 > limit || exhausted {
            break;
        }
    }
    let next_cursor = if shown.len() as u64 > limit {
        shown.truncate(limit as usize);
        shown.last().map(|r| r.id.clone())
    } else {
        None
    };
    let mut items = Vec::with_capacity(shown.len());
    for r in shown {
        items.push(repo_out(&state, &principal, r).await);
    }
    Ok(Json(RepoList { items, next_cursor }))
}

/// Deletes a repository. It can be restored for 30 days, then it and its git data are removed.
/// Needs step-up.
#[utoipa::path(
    operation_id = "repos_delete",
    delete,
    path = "/repos/{owner}/{repo}",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses(
        (status = 204),
        (status = 403, description = "`step_up_required`, or not yours", body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Already deleted", body = ErrorBody),
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let repo = load(&state, &principal, &owner, &name, Action::View).await?;
    if repo.deleted_at.is_some() {
        // Only its owner can still see it: tell them it is already gone.
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "conflict",
            "This repository is already deleted.",
        ));
    }
    permit(&principal, Action::Admin, &Resource::Repo(&repo))
        .map_err(|d| d.into_error("this repository"))?;
    step_up::require(&state, &principal, &headers).await?;
    let window = chrono::Duration::days(state.config.repos.restore_days);
    if !state.store.soft_delete_repo(&repo.id, window).await? {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "conflict",
            "This repository is already deleted.",
        ));
    }
    let me = principal.user().expect("permitted callers are signed in");
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: me.id.clone() },
        "repo.delete",
        Some(&repo.owner_id),
        json!({ "repo": repo.id, "full_name": format!("{}/{}", repo.owner_username, repo.name) }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Restores a deleted repository within its restore window.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/restore",
    tag = "repos",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses(
        (status = 200, body = RepoOut),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Not deleted", body = ErrorBody),
    )
)]
pub async fn restore(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<RepoOut>> {
    let repo = load(&state, &principal, &owner, &name, Action::View).await?;
    if repo.deleted_at.is_none() {
        permit(&principal, Action::Admin, &Resource::Repo(&repo))
            .map_err(|d| d.into_error("this repository"))?;
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "conflict",
            "This repository is not deleted.",
        ));
    }
    permit(&principal, Action::Restore, &Resource::Repo(&repo))
        .map_err(|d| d.into_error("this repository"))?;
    if !state.store.restore_repo(&repo.id).await? {
        return Err(repo_not_found());
    }
    let me = principal.user().expect("permitted callers are signed in");
    audit::record_after(
        &state,
        &ctx,
        Actor::User { id: me.id.clone() },
        "repo.restore",
        Some(&repo.owner_id),
        json!({ "repo": repo.id }),
    )
    .await;
    let mut repo = state
        .store
        .repo_by_id(&repo.id)
        .await?
        .ok_or_else(repo_not_found)?;
    state.conceal_unconfirmed(&mut repo);
    Ok(Json(repo_out(&state, &principal, repo).await))
}
