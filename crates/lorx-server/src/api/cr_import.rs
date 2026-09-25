//! Importing pull requests from GitHub as change requests (HAL-1594).
//!
//! The importer (`bit import github`) reads GitHub with its own credentials, which never reach
//! Lorx; pushes each pull request's head to `refs/imported/pull/<n>/head` (see
//! `hooks::imported_ref_refusal`); then sends the records here, in batches. Each becomes a change
//! request of the same number, with its state, dates and conversation credited to its GitHub
//! authors. Sending one again updates it and adds only what is new.

use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use lorx_core::Actor;
use lorx_db::{ImportedComment, ImportedCr, ImportedReview};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::repos::load;
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    git,
    state::AppState,
};

/// At most this many pull requests per request.
const BATCH: usize = 50;

#[derive(Deserialize, ToSchema)]
pub struct ImportRequest {
    /// `github`
    pub provider: String,
    pub items: Vec<ImportPull>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportPull {
    pub number: i64,
    /// Its page on GitHub.
    pub url: String,
    /// Who opened it (GitHub login).
    pub author: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// `open`, `draft`, `closed` or `merged`
    pub state: String,
    pub base_ref: String,
    pub head_ref: String,
    pub base_sha: String,
    /// Must be in the repository already: push it to `refs/imported/pull/<n>/head` first.
    pub head_sha: String,
    pub merge_sha: Option<String>,
    pub merged_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub merged_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub comments: Vec<ImportComment>,
    #[serde(default)]
    pub reviews: Vec<ImportReview>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportComment {
    pub url: String,
    pub author: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
    /// The review it belongs to (the review's `url`).
    pub review_url: Option<String>,
    /// The comment it answers (that comment's `url`).
    pub in_reply_to_url: Option<String>,
    /// On a line of the diff: the file, `new` or `old`, and the line (or lines).
    pub path: Option<String>,
    pub side: Option<String>,
    pub line: Option<i32>,
    pub start_line: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImportReview {
    pub url: String,
    pub author: String,
    /// `approve`, `request_changes` or `comment`
    pub verdict: String,
    #[serde(default)]
    pub body: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct ImportResult {
    pub items: Vec<ImportedItem>,
}

#[derive(Serialize, ToSchema)]
pub struct ImportedItem {
    pub number: i64,
    /// `created`, `updated` or `refused`
    pub status: String,
    pub comments_added: usize,
    pub reviews_added: usize,
    /// Why it was refused.
    pub error: Option<String>,
}

/// A GitHub login: letters, digits and hyphens, up to 39; or an app's, `name[bot]`.
fn login_ok(l: &str) -> bool {
    let name = l.strip_suffix("[bot]").unwrap_or(l);
    !name.is_empty()
        && name.len() <= 39
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn sha_ok(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn github(login: &str) -> String {
    format!("github:{login}")
}

/// What is wrong with one pull request, before looking at the repository.
fn check(p: &ImportPull) -> Result<(), String> {
    let on_github = |u: &str| u.starts_with("https://github.com/");
    if p.number < 1 {
        return Err("number must be 1 or more".into());
    }
    if !on_github(&p.url) {
        return Err("url must be a https://github.com/ page".into());
    }
    if !["open", "draft", "closed", "merged"].contains(&p.state.as_str()) {
        return Err("state must be open, draft, closed or merged".into());
    }
    if p.title.trim().is_empty() || p.title.chars().count() > 256 {
        return Err("title must be 1 to 256 characters".into());
    }
    for login in [Some(&p.author), p.merged_by.as_ref()]
        .into_iter()
        .flatten()
    {
        if !login_ok(login) {
            return Err(format!("{login:?} is not a GitHub login"));
        }
    }
    if !sha_ok(&p.base_sha)
        || !sha_ok(&p.head_sha)
        || p.merge_sha.as_deref().is_some_and(|s| !sha_ok(s))
    {
        return Err("base_sha, head_sha and merge_sha must be commit ids".into());
    }
    for c in &p.comments {
        if !on_github(&c.url) || !login_ok(&c.author) {
            return Err(format!("comment {}: needs a GitHub url and login", c.url));
        }
        if c.side.as_deref().is_some_and(|s| s != "new" && s != "old") {
            return Err(format!("comment {}: side must be new or old", c.url));
        }
    }
    for r in &p.reviews {
        if !on_github(&r.url) || !login_ok(&r.author) {
            return Err(format!("review {}: needs a GitHub url and login", r.url));
        }
        if !["approve", "request_changes", "comment"].contains(&r.verdict.as_str()) {
            return Err(format!(
                "review {}: verdict must be approve, request_changes or comment",
                r.url
            ));
        }
    }
    Ok(())
}

/// Imports pull requests from GitHub as change requests of the same numbers. The repository's
/// owner only. Each pull request's head must be pushed to `refs/imported/pull/<n>/head` first.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/import/change-requests",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = ImportRequest,
    responses(
        (status = 200, body = ImportResult, description = "What happened to each pull request"),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn import(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<ImportRequest>,
) -> ApiResult<Json<ImportResult>> {
    // The owner, with write access to both code and change requests: a browser session, or a
    // token allowed both (the one `bit auth login` gives; tokens never hold Admin).
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    permit(
        &principal,
        Action::Write(Area::Code),
        &Resource::Repo(&repo),
    )
    .map_err(|d| d.into_error("this repository's code"))?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    if user.id != repo.owner_id {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "Only the repository's owner can import into it.",
        ));
    }
    if req.provider != "github" {
        return Err(ApiError::field("provider", "Only github is supported."));
    }
    if req.items.is_empty() || req.items.len() > BATCH {
        return Err(ApiError::field(
            "items",
            &format!("Send 1 to {BATCH} pull requests at a time."),
        ));
    }
    let dir = state.data.repo(&repo.id);
    let mut out = Vec::new();
    let mut opened = Vec::new();
    for p in &req.items {
        let refused = |why: String| ImportedItem {
            number: p.number,
            status: "refused".into(),
            comments_added: 0,
            reviews_added: 0,
            error: Some(why),
        };
        if let Err(why) = check(p) {
            out.push(refused(why));
            continue;
        }
        // Its commits must be here: the diff and the review anchors read them.
        let mut missing = None;
        for (what, sha) in [("head", &p.head_sha), ("base", &p.base_sha)] {
            if git::rev_parse(&dir, &format!("{sha}^{{commit}}"))
                .await
                .is_err()
            {
                missing = Some(format!(
                    "its {what} commit {sha} is not in the repository (push it to refs/imported/pull/{}/head first)",
                    p.number
                ));
                break;
            }
        }
        if let Some(why) = missing {
            out.push(refused(why));
            continue;
        }
        let merge_base = git::merge_base(&dir, &p.base_sha, &p.head_sha)
            .await
            .map_err(ApiError::internal)?
            .unwrap_or_else(|| "0".repeat(p.head_sha.len()));
        let record = ImportedCr {
            number: p.number,
            source_url: p.url.clone(),
            author: github(&p.author),
            title: p.title.trim().to_owned(),
            body: p.body.clone(),
            state: p.state.clone(),
            base_ref: p.base_ref.clone(),
            head_ref: p.head_ref.clone(),
            base_sha: p.base_sha.clone(),
            head_sha: p.head_sha.clone(),
            merge_base_sha: merge_base,
            merge_sha: p.merge_sha.clone(),
            created_at: p.created_at,
            updated_at: p.updated_at,
            closed_at: p.closed_at,
            merged_at: p.merged_at,
            merged_by: p.merged_by.as_deref().map(github),
            comments: p
                .comments
                .iter()
                .map(|c| ImportedComment {
                    source_url: c.url.clone(),
                    author: github(&c.author),
                    body: c.body.clone(),
                    created_at: c.created_at,
                    review: c.review_url.clone(),
                    in_reply_to: c.in_reply_to_url.clone(),
                    path: c.path.clone(),
                    side: c.side.clone(),
                    line: c.line,
                    start_line: c.start_line,
                })
                .collect(),
            reviews: p
                .reviews
                .iter()
                .map(|r| ImportedReview {
                    source_url: r.url.clone(),
                    author: github(&r.author),
                    verdict: r.verdict.clone(),
                    body: r.body.clone(),
                    created_at: r.created_at,
                })
                .collect(),
        };
        match state.store.import_change_request(&repo.id, &record).await {
            Ok(report) => {
                if report.created && (p.state == "open" || p.state == "draft") {
                    opened.push(p.number);
                }
                out.push(ImportedItem {
                    number: p.number,
                    status: if report.created { "created" } else { "updated" }.into(),
                    comments_added: report.comments_added,
                    reviews_added: report.reviews_added,
                    error: None,
                });
            }
            Err(lorx_db::Error::ChangeRequestExists(n)) => out.push(refused(format!(
                "#{n} is already a change request here that was not imported from {}",
                p.url
            ))),
            Err(e) => return Err(e.into()),
        }
    }
    // An open pull request follows its branch here from now on, like any change request.
    for number in opened {
        if let Some(cr) = state.store.change_request(&repo.id, number).await?
            && let Err(e) = crate::change_requests::sync(
                &state,
                &repo,
                &cr,
                crate::change_requests::Cause::Catch {
                    actor_id: Some(&user.id),
                },
            )
            .await
        {
            tracing::warn!(error = %e, number, "catching an imported change request up failed");
        }
    }
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.import",
        Some(&repo.owner_id),
        serde_json::json!({
            "repo": repo.id,
            "provider": req.provider,
            "created": out.iter().filter(|i| i.status == "created").count(),
            "updated": out.iter().filter(|i| i.status == "updated").count(),
            "refused": out.iter().filter(|i| i.status == "refused").count(),
        }),
    )
    .await;
    Ok(Json(ImportResult { items: out }))
}
