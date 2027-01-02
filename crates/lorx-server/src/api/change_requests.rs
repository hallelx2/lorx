//! Change requests (HAL-1435): open one from a branch to another, list, view, edit, close and
//! reopen; see its files and commits against the merge base, per revision.
//!
//! Reading needs read access to change requests; the files and commits also need read access
//! to code. Opening, editing, closing and reopening need write access to change requests.
//! Revisions come from pushes (see `crate::change_requests`), never from this API.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use lorx_core::{Actor, Event, Repo};
use lorx_db::{ChangeRequest, CrEdit, CrFilter, CrState, NewChangeRequest, NewEvent};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use super::{
    code::{resolve_commits, with_repo},
    repos::load,
};
use crate::{
    audit,
    auth::context::RequestContext,
    authz::{Action, Area, Principal, Resource, permit},
    change_requests::updated_event,
    code::{self, CodeError, CommitOut, DiffFile},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

const ZERO: &str = "0000000000000000000000000000000000000000";

#[derive(Debug, Serialize, ToSchema)]
pub struct BranchSide {
    /// The branch name.
    pub r#ref: String,
    /// Where it stood at the request's last update.
    pub sha: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HeadSide {
    pub r#ref: String,
    pub sha: String,
    /// The branch was deleted; the request keeps its last state.
    pub deleted: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevisionOut {
    /// 1 for the state it was opened with, then one per push to the head.
    pub number: i32,
    pub head_sha: String,
    pub base_sha: String,
    pub merge_base: Option<String>,
    pub pushed_by: Option<String>,
    /// The push rewrote the head's history.
    pub forced: bool,
    pub created_at: DateTime<Utc>,
}

/// Imported from another forge (HAL-1594): who wrote it there, and where it was.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ImportedOut {
    /// `github`
    pub provider: String,
    /// Their name there.
    pub login: String,
    /// Their profile there.
    pub profile_url: String,
    /// The original, when known.
    pub from: Option<String>,
}

impl ImportedOut {
    /// From `github:<login>` and the source URL.
    pub fn new(author: Option<&str>, from: Option<&str>) -> Option<Self> {
        let (provider, login) = author?.split_once(':')?;
        let profile_url = match provider {
            "github" => format!("https://github.com/{login}"),
            _ => return None,
        };
        Some(ImportedOut {
            provider: provider.to_owned(),
            login: login.to_owned(),
            profile_url,
            from: from.map(str::to_owned),
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TimelineEntry {
    /// `opened`, `revision`, `retitled`, `edited`, `ready`, `draft`, `base_changed`, `closed`,
    /// `reopened`, `merged`, `head_deleted`, `head_restored`, `revert_opened`,
    /// `auto_merge_enabled`, `auto_merge_disabled`
    pub kind: String,
    pub actor: Option<String>,
    /// What changed: `{ revision, head, before, forced }` for a revision, `{ from, to }` for a
    /// new title or base, `{ sha }` for a merge, `{ reason }` for a close, `{ number, branch }` for a revert opened,
    /// `{ method, delete_branch }` for auto-merge enabled, `{ reason }` for it disabled.
    #[schema(value_type = Object)]
    pub data: serde_json::Value,
    pub at: DateTime<Utc>,
    /// For imported history: who did it on the forge it came from (`actor` is then null).
    pub imported: Option<ImportedOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CrSummary {
    pub number: i64,
    pub title: String,
    /// `open`, `draft`, `merged` or `closed`
    pub state: String,
    pub author: Option<String>,
    pub base: BranchSide,
    pub head: HeadSide,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub merged_at: Option<DateTime<Utc>>,
    /// Imported from another forge: who opened it there, and the original (`author` is then
    /// null).
    pub imported: Option<ImportedOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CrViewer {
    /// Edit the title, body, draft state and base; close and reopen.
    pub can_edit: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MergeableOut {
    /// `unknown` (being worked out), `clean`, `conflicts` or `unrelated`.
    pub state: String,
    /// The files that conflict; `GET …/conflicts` has their texts.
    pub conflicts: Vec<String>,
    pub checked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CrDetail {
    #[serde(flatten)]
    pub summary: CrSummary,
    pub body: String,
    /// `None` when the head and base share no history.
    pub merge_base: Option<String>,
    pub merged_by: Option<String>,
    /// The base's tip when the request was merged.
    pub merge_sha: Option<String>,
    pub revisions: Vec<RevisionOut>,
    pub timeline: Vec<TimelineEntry>,
    /// Whether it merges cleanly into its base, for the head and base it has now (open
    /// requests only; a `change_request_mergeability` event follows each new answer).
    pub mergeable: Option<MergeableOut>,
    /// Armed to merge itself once everything required of it passes.
    pub auto_merge: Option<AutoMergeOut>,
    /// What the base's branch rules still want before it can merge (HAL-1504): CI to pass on
    /// the head, the review to find nothing at their severity. Empty: nothing in the gate
    /// stops it. Open requests only; a `change_request_updated` event follows when a CI run on
    /// the head finishes.
    pub merge_blockers: Vec<crate::merge_gate::Blocker>,
    pub viewer: CrViewer,
    /// Checks and deployments other GitHub Apps reported for the head commit.
    pub checks: crate::github_external::CommitChecksOut,
    /// Linear issues named in the title, body or head branch.
    pub linear_issues: Vec<crate::github_external::LinearIssueOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AutoMergeOut {
    /// `merge`, `squash` or `rebase`.
    pub method: String,
    pub delete_branch: bool,
    pub commit_title: Option<String>,
    pub commit_message: Option<String>,
    /// Who armed it: it merges as them.
    pub enabled_by: Option<String>,
    pub enabled_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CrTotalsOut {
    pub open: u64,
    pub merged: u64,
    pub closed: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CrList {
    pub items: Vec<CrSummary>,
    /// Counts per state for the same filters (whatever `state` asked for).
    pub totals: CrTotalsOut,
    pub next_cursor: Option<String>,
}

fn opt_sha(s: &str) -> Option<String> {
    (!s.bytes().all(|b| b == b'0')).then(|| s.to_owned())
}

/// Usernames for account ids, looked up once each.
struct Names(std::collections::HashMap<String, Option<String>>);

impl Names {
    fn new() -> Self {
        Self(std::collections::HashMap::new())
    }

    async fn of(&mut self, state: &AppState, id: Option<&str>) -> ApiResult<Option<String>> {
        let Some(id) = id else { return Ok(None) };
        if let Some(n) = self.0.get(id) {
            return Ok(n.clone());
        }
        let n = state.store.user_by_id(id).await?.map(|u| u.username);
        self.0.insert(id.to_owned(), n.clone());
        Ok(n)
    }
}

async fn summary(state: &AppState, names: &mut Names, cr: &ChangeRequest) -> ApiResult<CrSummary> {
    Ok(CrSummary {
        number: cr.number,
        title: cr.title.clone(),
        state: cr.state.as_str().to_owned(),
        author: names.of(state, cr.author_id.as_deref()).await?,
        base: BranchSide {
            r#ref: cr.base_ref.clone(),
            sha: cr.base_sha.clone(),
        },
        head: HeadSide {
            r#ref: cr.head_ref.clone(),
            sha: cr.head_sha.clone(),
            deleted: cr.head_deleted,
        },
        created_at: cr.created_at,
        updated_at: cr.updated_at,
        closed_at: cr.closed_at,
        merged_at: cr.merged_at,
        imported: ImportedOut::new(cr.imported_author.as_deref(), cr.imported_from.as_deref()),
    })
}

pub(super) async fn detail(
    state: &AppState,
    principal: &Principal,
    repo: &Repo,
    cr: ChangeRequest,
) -> ApiResult<CrDetail> {
    // The request and its revisions as of one moment (HAL-2303). A push landing between the two
    // reads would show its revision beside the old head, so the request is read again after its
    // revisions, until it did not move meanwhile. A revision and its head are one commit.
    // Under pushes that never stop, the last pair read is used: its revisions are then older
    // than its head, never newer.
    let mut cr = cr;
    let mut stored;
    let mut tries = 0;
    loop {
        stored = state.store.cr_revisions(&cr.id).await?;
        tries += 1;
        match state.store.change_request(&cr.repo_id, cr.number).await? {
            Some(now)
                if tries < 5
                    && (now.updated_at != cr.updated_at || now.head_sha != cr.head_sha) =>
            {
                cr = now
            }
            _ => break,
        }
    }
    let mut names = Names::new();
    let mut revisions = Vec::new();
    for r in stored {
        revisions.push(RevisionOut {
            number: r.number,
            merge_base: opt_sha(&r.merge_base_sha),
            pushed_by: names.of(state, r.pusher_id.as_deref()).await?,
            head_sha: r.head_sha,
            base_sha: r.base_sha,
            forced: r.forced,
            created_at: r.created_at,
        });
    }
    let mut timeline = Vec::new();
    for e in state.store.cr_timeline(&cr.id).await? {
        let data: serde_json::Value =
            serde_json::from_str(&e.data).unwrap_or(serde_json::Value::Null);
        timeline.push(TimelineEntry {
            actor: names.of(state, e.actor_id.as_deref()).await?,
            imported: ImportedOut::new(
                data["imported_actor"].as_str(),
                data["imported_from"].as_str(),
            ),
            data,
            kind: e.kind,
            at: e.created_at,
        });
    }
    let mergeable = cr.state.is_open().then(|| {
        if cr.mergeability.state == "unknown" {
            // Not worked out for this head and base yet: in the background (once, however
            // many look), answered live.
            crate::change_requests::schedule_mergeability(state, repo, cr.number);
        }
        MergeableOut {
            state: cr.mergeability.state.clone(),
            conflicts: cr.mergeability.conflicts.clone(),
            checked_at: cr.mergeability.at,
        }
    });
    let merge_blockers = if cr.state.is_open() {
        crate::merge_gate::blockers(
            state,
            repo,
            &cr.base_ref,
            &cr.head_sha,
            opt_sha(&cr.merge_base_sha).as_deref(),
        )
        .await?
    } else {
        Vec::new()
    };
    let auto_merge = match cr.auto_merge.clone() {
        Some(a) => Some(AutoMergeOut {
            enabled_by: names.of(state, Some(&a.by_id)).await?,
            method: a.method,
            delete_branch: a.delete_branch,
            commit_title: a.commit_title,
            commit_message: a.commit_message,
            enabled_at: a.at,
        }),
        None => None,
    };
    let checks = crate::github_external::report(state, &repo.id, &cr.head_sha).await;
    let linear_issues = crate::github_external::linear_issues(&[&cr.title, &cr.body, &cr.head_ref]);
    Ok(CrDetail {
        mergeable,
        auto_merge,
        summary: summary(state, &mut names, &cr).await?,
        merged_by: names.of(state, cr.merged_by_id.as_deref()).await?,
        merge_base: opt_sha(&cr.merge_base_sha),
        merge_sha: cr.merge_sha.clone(),
        merge_blockers,
        body: cr.body,
        revisions,
        timeline,
        viewer: CrViewer {
            can_edit: permit(
                principal,
                Action::Write(Area::ChangeRequests),
                &Resource::Repo(repo),
            )
            .is_ok(),
        },
        checks,
        linear_issues,
    })
}

pub(super) async fn find(state: &AppState, repo: &Repo, number: i64) -> ApiResult<ChangeRequest> {
    state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))
}

#[derive(Deserialize, IntoParams)]
pub struct ListQuery {
    /// `open` (with drafts), `draft`, `merged`, `closed` or `all`; `open` by default.
    pub state: Option<String>,
    /// A username.
    pub author: Option<String>,
    /// Words in the title.
    pub q: Option<String>,
    /// `new` (default), `old` or `updated`.
    pub sort: Option<String>,
    pub cursor: Option<String>,
    /// Up to 100; 30 by default.
    pub limit: Option<u64>,
}

/// A repository's change requests.
#[utoipa::path(
    operation_id = "change_requests_list",
    get,
    path = "/repos/{owner}/{repo}/crs",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ListQuery),
    responses((status = 200, body = CrList), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn list(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<CrList>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let st =
        match q.state.as_deref() {
            None | Some("open") => Some(CrState::Open),
            Some("all") => None,
            Some(s) => Some(CrState::parse(s).ok_or_else(|| {
                ApiError::field("state", "Use open, draft, merged, closed or all.")
            })?),
        };
    let author_id = match q.author.as_deref() {
        Some(a) => match state.store.user_by_username(a).await? {
            Some(u) => Some(u.id),
            // Nobody by that name wrote anything.
            None => Some("-".into()),
        },
        None => None,
    };
    let offset: u64 = match q.cursor.as_deref() {
        None => 0,
        Some(c) => c
            .parse()
            .map_err(|_| ApiError::field("cursor", "Use the next_cursor of the previous page."))?,
    };
    let (rows, totals, more) = state
        .store
        .change_requests(
            &repo.id,
            &CrFilter {
                state: st,
                author_id,
                q: q.q.clone(),
                sort: q.sort.clone(),
                offset,
                limit: q.limit.unwrap_or(30),
            },
        )
        .await?;
    let mut names = Names::new();
    let mut items = Vec::new();
    for cr in &rows {
        items.push(summary(&state, &mut names, cr).await?);
    }
    Ok(Json(CrList {
        next_cursor: more.then(|| (offset + rows.len() as u64).to_string()),
        items,
        totals: CrTotalsOut {
            open: totals.open,
            merged: totals.merged,
            closed: totals.closed,
        },
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewCrRequest {
    /// The branch to merge into; the repository's default branch if absent.
    pub base: Option<String>,
    /// The branch with the change.
    pub head: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub draft: bool,
}

pub(super) fn check_title(title: &str) -> ApiResult<()> {
    if title.trim().is_empty() || title.chars().count() > 256 {
        return Err(ApiError::field(
            "title",
            "Give it a title (up to 256 characters).",
        ));
    }
    if title.chars().any(char::is_control) {
        return Err(ApiError::field("title", "Use printable characters only."));
    }
    Ok(())
}

/// Where the base and head stand and their merge base, checked for a request between them.
async fn pair(
    state: &AppState,
    repo: &Repo,
    base: &str,
    head: &str,
) -> ApiResult<(String, String, String)> {
    let (b, h) = (base.to_owned(), head.to_owned());
    let (base_tip, head_tip, merge_base, ahead) = with_repo(state, repo, move |r| {
        let base_tip = code::branch_tip(r, &b)?;
        let head_tip = code::branch_tip(r, &h)?;
        let (Some(bt), Some(ht)) = (base_tip, head_tip) else {
            return Ok((base_tip, head_tip, None, false));
        };
        let mb = code::merge_base_of(r, bt, ht)?;
        // Something to merge: the head has commits the base does not.
        let ahead = !code::is_ancestor(r, ht, bt)?;
        Ok((Some(bt), Some(ht), mb, ahead))
    })
    .await?;
    let Some(base_tip) = base_tip else {
        return Err(ApiError::field(
            "base",
            &format!("There is no branch {base:?}."),
        ));
    };
    let Some(head_tip) = head_tip else {
        return Err(ApiError::field(
            "head",
            &format!("There is no branch {head:?}."),
        ));
    };
    let Some(merge_base) = merge_base else {
        return Err(ApiError::field(
            "head",
            &format!("{head} and {base} share no history, so there is nothing to compare."),
        ));
    };
    if !ahead {
        return Err(ApiError::field(
            "head",
            &format!("{head} has no commits that {base} does not have."),
        ));
    }
    Ok((
        base_tip.to_string(),
        head_tip.to_string(),
        merge_base.to_string(),
    ))
}

fn opened_event(repo: &Repo, number: i64, head: &str, base: &str, head_sha: &str) -> NewEvent {
    let event = Event::ChangeRequestOpened {
        repo: repo.slug(),
        number: number as u64,
        head: head.to_owned(),
        base: base.to_owned(),
        head_sha: Some(head_sha.to_owned()),
    };
    NewEvent {
        kind: event.kind().to_owned(),
        repo_id: Some(repo.id.clone()),
        payload: serde_json::to_string(&event).expect("event serialises"),
    }
}

/// Opens a change request from `head` to `base`.
#[utoipa::path(
    operation_id = "change_requests_create",
    post,
    path = "/repos/{owner}/{repo}/crs",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = NewCrRequest,
    responses(
        (status = 201, body = CrDetail),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`change_request_exists`: one is already open for these branches (its number is in the message)", body = ErrorBody),
        (status = 422, description = "A branch is missing, the branches are the same or share no history, or the head has nothing new", body = ErrorBody),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<NewCrRequest>,
) -> ApiResult<(StatusCode, Json<CrDetail>)> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let base = req
        .base
        .clone()
        .unwrap_or_else(|| repo.default_branch.clone());
    let cr = open_request(
        &state,
        &ctx,
        &repo,
        &user,
        req.title.trim(),
        &req.body,
        &base,
        &req.head,
        req.draft,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(detail(&state, &principal, &repo, cr).await?),
    ))
}

/// Opens a request from `head` into `base` by `user`, caught up with any push since, and
/// audited: what creating one through the API and opening a revert share.
#[allow(clippy::too_many_arguments)]
pub(super) async fn open_request(
    state: &AppState,
    ctx: &RequestContext,
    repo: &Repo,
    user: &lorx_core::User,
    title: &str,
    body: &str,
    base: &str,
    head: &str,
    draft: bool,
) -> ApiResult<ChangeRequest> {
    check_title(title)?;
    if base == head {
        return Err(ApiError::field(
            "head",
            "The head and the base are the same branch.",
        ));
    }
    let (base_sha, head_sha, merge_base) = pair(state, repo, base, head).await?;
    let opened = state
        .store
        .open_change_request(
            NewChangeRequest {
                repo_id: &repo.id,
                title,
                body,
                author_id: &user.id,
                base_ref: base,
                head_ref: head,
                draft,
                base_sha: &base_sha,
                head_sha: &head_sha,
                merge_base_sha: &merge_base,
            },
            |n| vec![opened_event(repo, n, head, base, &head_sha)],
        )
        .await;
    let cr = match opened {
        Ok(cr) => cr,
        Err(lorx_db::Error::ChangeRequestExists(n)) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_exists",
                format!("#{n} is already open from {head} to {base}."),
            ));
        }
        Err(e) => return Err(e.into()),
    };
    state.events.notify();
    // A push to either branch between reading them and opening: caught up now.
    if let Err(e) = crate::change_requests::sync(
        state,
        repo,
        &cr,
        crate::change_requests::Cause::Catch {
            actor_id: Some(&user.id),
        },
    )
    .await
    {
        tracing::warn!(error = %e, "catching a new change request up failed");
    }
    let cr = find(state, repo, cr.number).await?;
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "change_request.open",
        Some(&repo.owner_id),
        json!({ "repo": repo.id, "number": cr.number, "head": cr.head_ref, "base": cr.base_ref }),
    )
    .await;
    Ok(cr)
}

/// One change request: its revisions and its timeline.
#[utoipa::path(
    operation_id = "change_requests_get",
    get,
    path = "/repos/{owner}/{repo}/crs/{number}",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = CrDetail), (status = 404, body = ErrorBody))
)]
pub async fn get(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<CrDetail>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let cr = find(&state, &repo, number).await?;
    Ok(Json(detail(&state, &principal, &repo, cr).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct EditCrRequest {
    pub title: Option<String>,
    pub body: Option<String>,
    /// `true` to make it a draft again, `false` to mark it ready for review.
    pub draft: Option<bool>,
    /// A new base branch.
    pub base: Option<String>,
}

/// Changes a request's title, body, draft state or base.
#[utoipa::path(
    operation_id = "change_requests_update",
    patch,
    path = "/repos/{owner}/{repo}/crs/{number}",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = EditCrRequest,
    responses(
        (status = 200, body = CrDetail),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`change_request_closed` (merged or closed requests keep their base), or `change_request_exists` for the new base", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<EditCrRequest>,
) -> ApiResult<Json<CrDetail>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let cr = find(&state, &repo, number).await?;
    if let Some(t) = &req.title {
        check_title(t)?;
    }
    let base = match req.base.as_deref().filter(|b| *b != cr.base_ref) {
        Some(b) => {
            if !cr.state.is_open() {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "change_request_closed",
                    "Only an open change request can move to another base.",
                ));
            }
            if b == cr.head_ref {
                return Err(ApiError::field(
                    "base",
                    "The base cannot be the head branch.",
                ));
            }
            let (base_sha, _, merge_base) = pair(&state, &repo, b, &cr.head_ref).await?;
            Some((b.to_owned(), base_sha, merge_base))
        }
        None => None,
    };
    let moved_base = base.is_some();
    // The event names the request as it will be.
    let mut after = cr.clone();
    if let Some((b, _, _)) = &base {
        after.base_ref = b.clone();
    }
    let edited = state
        .store
        .edit_change_request(
            &cr.id,
            &user.id,
            CrEdit {
                title: req.title.map(|t| t.trim().to_owned()),
                body: req.body,
                draft: req.draft,
                base,
            },
            vec![updated_event(&repo, &after)],
        )
        .await;
    let cr = match edited {
        Ok(Some(cr)) => cr,
        Ok(None) => return Err(ApiError::not_found("Change request not found.")),
        Err(lorx_db::Error::ChangeRequestNotOpen) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_closed",
                "The change request was closed or merged meanwhile; its base and draft state stay as they were.",
            ));
        }
        Err(lorx_db::Error::ChangeRequestExists(n)) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_exists",
                format!("#{n} is already open between these branches."),
            ));
        }
        Err(e) => return Err(e.into()),
    };
    state.events.notify();
    let cr = if moved_base {
        // The new base may have moved since it was read.
        if let Err(e) = crate::change_requests::sync(
            &state,
            &repo,
            &cr,
            crate::change_requests::Cause::Catch {
                actor_id: Some(&user.id),
            },
        )
        .await
        {
            tracing::warn!(error = %e, "catching a change request up failed");
        }
        find(&state, &repo, number).await?
    } else {
        cr
    };
    // Marked ready, it may be all an armed request waited for.
    crate::auto_merge::schedule(&state, &repo, number);
    Ok(Json(detail(&state, &principal, &repo, cr).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct CloseRequest {
    /// Shown on the timeline.
    pub reason: Option<String>,
}

async fn set_closed(
    state: AppState,
    principal: Principal,
    owner: String,
    name: String,
    number: i64,
    close: bool,
    reason: Option<String>,
) -> ApiResult<Json<CrDetail>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Write(Area::ChangeRequests),
    )
    .await?;
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let cr = find(&state, &repo, number).await?;
    let reason = reason
        .map(|r| r.trim().chars().take(500).collect::<String>())
        .filter(|r| !r.is_empty());
    if !close && cr.state == CrState::Closed {
        // Its head may have reached its base while it was closed.
        let (head_ref, base_ref, last_head) = (
            cr.head_ref.clone(),
            cr.base_ref.clone(),
            cr.head_sha.clone(),
        );
        let merged = with_repo(&state, &repo, move |r| {
            let head = code::branch_tip(r, &head_ref)?.or_else(|| {
                gix::ObjectId::from_hex(last_head.as_bytes())
                    .ok()
                    .filter(|id| r.has_object(*id))
            });
            match (head, code::branch_tip(r, &base_ref)?) {
                (Some(h), Some(b)) => code::is_ancestor(r, h, b),
                _ => Ok(false),
            }
        })
        .await?;
        if merged {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "already_merged",
                format!(
                    "{} is already in {}: there is nothing left to merge.",
                    cr.head_ref, cr.base_ref
                ),
            ));
        }
    }
    let moved = state
        .store
        .set_closed(
            &cr.id,
            close,
            &user.id,
            reason.as_deref(),
            vec![updated_event(&repo, &cr)],
        )
        .await;
    match moved {
        Ok(true) => state.events.notify(),
        Ok(false) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_state",
                if close {
                    "Only an open change request can be closed."
                } else {
                    "Only a closed change request can be reopened (a merged one stays merged)."
                },
            ));
        }
        Err(lorx_db::Error::ChangeRequestExists(n)) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_exists",
                format!("#{n} is open for these branches now; that one carries on instead."),
            ));
        }
        Err(e) => return Err(e.into()),
    }
    let mut cr = find(&state, &repo, number).await?;
    if !close {
        // Pushes made while it was closed were not followed: catch up.
        if let Err(e) = crate::change_requests::sync(
            &state,
            &repo,
            &cr,
            crate::change_requests::Cause::Catch {
                actor_id: Some(&user.id),
            },
        )
        .await
        {
            tracing::warn!(error = %e, "catching a reopened change request up failed");
        }
        cr = find(&state, &repo, number).await?;
    }
    Ok(Json(detail(&state, &principal, &repo, cr).await?))
}

/// Closes an open request without merging it.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/close",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = CloseRequest,
    responses((status = 200, body = CrDetail), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub async fn close(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    body: Option<Json<CloseRequest>>,
) -> ApiResult<Json<CrDetail>> {
    let reason = body.and_then(|Json(b)| b.reason);
    set_closed(state, principal, owner, name, number, true, reason).await
}

/// Reopens a closed request.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/reopen",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = CrDetail), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub async fn reopen(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<CrDetail>> {
    set_closed(state, principal, owner, name, number, false, None).await
}

#[derive(Deserialize, IntoParams)]
pub struct FilesQuery {
    /// The revision to show (the latest by default).
    pub revision: Option<i32>,
    /// Only what changed since this revision: the head then against the head now.
    pub since_revision: Option<i32>,
    /// Only this file, with all its hunks.
    pub file: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct CrFiles {
    pub revision: i32,
    /// What the files are compared against: the merge base, or the earlier revision's head.
    pub from: String,
    pub to: String,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<DiffFile>,
    /// More files changed than are listed (over 3,000).
    pub files_truncated: bool,
}

/// Reading code through a request needs read access to code too.
async fn readable_code(
    state: &AppState,
    principal: &Principal,
    owner: &str,
    name: &str,
) -> ApiResult<Repo> {
    let repo = load(
        state,
        principal,
        owner,
        name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    permit(principal, Action::Read(Area::Code), &Resource::Repo(&repo))
        .map_err(|d| d.into_error("this repository's code"))?;
    Ok(repo)
}

/// The files a request changes: its head against the merge base with its base, as
/// `git diff base...head` shows them, for any revision.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/crs/{number}/files",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), FilesQuery),
    responses((status = 200, body = CrFiles), (status = 404, body = ErrorBody))
)]
pub async fn files(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Query(q): Query<FilesQuery>,
) -> ApiResult<Json<CrFiles>> {
    let repo = readable_code(&state, &principal, &owner, &name).await?;
    let cr = find(&state, &repo, number).await?;
    let revisions = state.store.cr_revisions(&cr.id).await?;
    let pick = |n: Option<i32>| -> ApiResult<lorx_db::Revision> {
        match n {
            None => revisions
                .last()
                .cloned()
                .ok_or_else(|| ApiError::not_found("This change request has no revisions.")),
            Some(n) => revisions
                .iter()
                .find(|r| r.number == n)
                .cloned()
                .ok_or_else(|| ApiError::not_found(format!("There is no revision {n}."))),
        }
    };
    let rev = pick(q.revision)?;
    let latest = revisions.last().is_some_and(|l| l.number == rev.number);
    // The latest revision is compared with the merge base as it is now (the base may have
    // moved, or taken in some of the head); an earlier one with the merge base it had.
    let merge_base = if latest {
        cr.merge_base_sha.clone()
    } else {
        rev.merge_base_sha.clone()
    };
    let from = match q.since_revision {
        Some(n) => pick(Some(n))?.head_sha,
        None if merge_base == ZERO => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "unrelated_histories",
                "The head and base of this revision share no history.",
            ));
        }
        None => merge_base,
    };
    let only = match q.file.as_deref() {
        Some(f) => Some(code::clean_path(Some(f))?),
        None => None,
    };
    let (from2, to2) = (from.clone(), rev.head_sha.clone());
    let (files, files_truncated) = with_repo(&state, &repo, move |r| {
        let parse =
            |s: &str| gix::ObjectId::from_hex(s.as_bytes()).map_err(|_| CodeError::RefNotFound);
        let (a, b) = (parse(&from2)?, parse(&to2)?);
        // A force-push may leave an old revision's commits unreachable, and a gc may drop
        // them: then the revision cannot be shown any more.
        if !r.has_object(a) || !r.has_object(b) {
            return Err(CodeError::RefNotFound);
        }
        code::diff_trees(
            r,
            Some(code::tree_of(r, a)?),
            code::tree_of(r, b)?,
            only.as_deref(),
        )
    })
    .await?;
    Ok(Json(CrFiles {
        revision: rev.number,
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        from,
        to: rev.head_sha,
        files,
        files_truncated,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct CrCommits {
    /// The head's commits that the base does not have, oldest first (the first 250).
    pub items: Vec<CommitOut>,
    /// How many there are in all.
    pub total: u64,
}

/// A request's commits: what its head has that its base does not.
#[utoipa::path(
    operation_id = "change_requests_commits",
    get,
    path = "/repos/{owner}/{repo}/crs/{number}/commits",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = CrCommits), (status = 404, body = ErrorBody))
)]
pub async fn commits(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<CrCommits>> {
    let repo = readable_code(&state, &principal, &owner, &name).await?;
    let cr = find(&state, &repo, number).await?;
    let (base, head) = (cr.base_sha.clone(), cr.head_sha.clone());
    let (items, total) = with_repo(&state, &repo, move |r| {
        let parse =
            |s: &str| gix::ObjectId::from_hex(s.as_bytes()).map_err(|_| CodeError::RefNotFound);
        let (b, h) = (parse(&base)?, parse(&head)?);
        if !r.has_object(b) || !r.has_object(h) {
            return Err(CodeError::RefNotFound);
        }
        code::range_commits(r, b, h)
    })
    .await?;
    let mut items = items;
    resolve_commits(&state, items.iter_mut()).await?;
    Ok(Json(CrCommits { items, total }))
}
