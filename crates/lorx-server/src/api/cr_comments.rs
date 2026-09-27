//! Comments and reviews on change requests (HAL-1436).
//!
//! **Threads.** A thread is general, or anchored to lines of a file as they were in one
//! revision: the head's version (`side: new`) or the merge base's (`side: old`). Where an
//! anchored thread is now is worked out when it is read, against the latest revision: the file
//! followed across renames, the lines through the changes above them. A thread whose lines were
//! changed or removed is `outdated`, still shown where it was written, never lost.
//!
//! **Who.** Reading needs read access to change requests. Commenting, replying and reviewing
//! need a signed-in account that can read them (as on other hosts, anyone who can see a public
//! repository's change requests can take part); a token needs write access to change requests.
//! Resolving is for the thread's author, the request's author and those who can write to it.
//! Editing is for a comment's author; deleting also for the repository's admins.
//! A request's author may comment on it but not approve it or request changes.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use lorx_core::{Event, Repo, User};
use lorx_db::{Anchor, ChangeRequest, Comment, NewComment, NewEvent, NewReview, Revision};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{code::with_repo, repos::load};
use crate::{
    authz::{Action, Area, Principal, Resource, permit},
    code::{self, CodeError},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

const MAX_BODY: usize = 65_536;
const ZERO: &str = "0000000000000000000000000000000000000000";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AnchorIn {
    /// The revision the lines are in; the latest by default.
    pub revision: Option<i32>,
    pub path: String,
    /// `new` (the head's version, by default) or `old` (the merge base's).
    pub side: Option<String>,
    /// The first line, 1-based.
    pub line: i32,
    /// The last line, inclusive; `line` by default.
    pub end_line: Option<i32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AnchorOut {
    pub revision: i32,
    pub path: String,
    pub side: String,
    pub line: i32,
    pub end_line: i32,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Position {
    pub path: String,
    pub line: i32,
    pub end_line: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CommentOut {
    pub id: String,
    pub author: Option<String>,
    /// Empty once deleted.
    pub body: String,
    pub deleted: bool,
    pub created_at: DateTime<Utc>,
    pub edited_at: Option<DateTime<Utc>>,
    /// Written as part of this review.
    pub review: Option<String>,
    /// Imported from another forge: who wrote it there (`author` is then null).
    pub imported: Option<super::change_requests::ImportedOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ThreadOut {
    /// The thread's first comment.
    pub id: String,
    /// Where it was written; `null` for a general thread.
    pub anchor: Option<AnchorOut>,
    /// Where those lines are in the latest revision; `null` when outdated or general.
    pub position: Option<Position>,
    /// Its lines were changed or removed since it was written.
    pub outdated: bool,
    pub resolved: bool,
    pub resolved_by: Option<String>,
    pub comments: Vec<CommentOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ThreadList {
    pub threads: Vec<ThreadOut>,
    /// The revision positions are given in.
    pub revision: i32,
    /// Whether `position` and `outdated` were worked out: not for callers without read access
    /// to the code, nor when that takes too long on a vast change.
    pub positions_computed: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReviewOut {
    pub id: String,
    pub author: Option<String>,
    /// `approve`, `request_changes` or `comment`
    pub verdict: String,
    pub body: String,
    pub revision: i32,
    /// Given on an earlier revision than the latest.
    pub stale: bool,
    pub created_at: DateTime<Utc>,
    /// The threads it opened.
    pub threads: Vec<String>,
    /// Imported from another forge: who gave it there (`author` is then null).
    pub imported: Option<super::change_requests::ImportedOut>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReviewList {
    pub items: Vec<ReviewOut>,
}

struct Names(HashMap<String, Option<String>>);

impl Names {
    fn new() -> Self {
        Self(HashMap::new())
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

async fn find(state: &AppState, repo: &Repo, number: i64) -> ApiResult<ChangeRequest> {
    state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))
}

/// Taking part (commenting, replying, reviewing): a signed-in account that can read the
/// request; a token that may write to change requests.
fn may_take_part(principal: &Principal, repo: &Repo) -> ApiResult<User> {
    let user = principal
        .user()
        .cloned()
        .ok_or_else(ApiError::unauthenticated)?;
    let needed = match principal {
        Principal::Token { .. } => Action::Write(Area::ChangeRequests),
        _ => Action::Read(Area::ChangeRequests),
    };
    permit(principal, needed, &Resource::Repo(repo))
        .map_err(|d| d.into_error("this change request"))?;
    Ok(user)
}

fn check_body(body: &str) -> ApiResult<()> {
    if body.trim().is_empty() {
        return Err(ApiError::field("body", "Write something."));
    }
    if body.chars().count() > MAX_BODY {
        return Err(ApiError::field("body", "Up to 65,536 characters."));
    }
    Ok(())
}

fn commented_event(
    repo: &Repo,
    cr: &ChangeRequest,
    action: &str,
    comment: &str,
    thread: Option<&str>,
    author: &str,
) -> NewEvent {
    let event = Event::ChangeRequestCommented {
        repo: repo.slug(),
        number: cr.number as u64,
        action: action.to_owned(),
        comment: comment.to_owned(),
        thread: thread.map(str::to_owned),
        author: author.to_owned(),
    };
    NewEvent {
        kind: event.kind().to_owned(),
        repo_id: Some(repo.id.clone()),
        payload: serde_json::to_string(&event).expect("event serialises"),
    }
}

/// A request's revisions, the latest with the request's current merge base (the base may have
/// moved since it was made), as its files show it.
async fn revisions_of(state: &AppState, cr: &ChangeRequest) -> ApiResult<Vec<Revision>> {
    let mut revisions = state.store.cr_revisions(&cr.id).await?;
    if let Some(last) = revisions.last_mut() {
        last.merge_base_sha = cr.merge_base_sha.clone();
    }
    Ok(revisions)
}

/// Anchors read the code: they need read access to it, as the files do.
fn reads_code(principal: &Principal, repo: &Repo) -> bool {
    permit(principal, Action::Read(Area::Code), &Resource::Repo(repo)).is_ok()
}

fn no_code_access() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Commenting on lines of a file needs read access to this repository's code.",
    )
}

/// The commit a side of a revision reads: the head, or the merge base.
fn side_commit(rev: &Revision, side: &str) -> Option<String> {
    let sha = if side == "old" {
        &rev.merge_base_sha
    } else {
        &rev.head_sha
    };
    (sha != ZERO).then(|| sha.clone())
}

fn oid(s: &str) -> Result<gix::ObjectId, CodeError> {
    gix::ObjectId::from_hex(s.as_bytes()).map_err(|_| CodeError::RefNotFound)
}

/// Checks an anchor against its revision: the file is there, as text, and has those lines.
async fn anchor_for(
    state: &AppState,
    repo: &Repo,
    revisions: &[Revision],
    a: &AnchorIn,
) -> ApiResult<Anchor> {
    let rev = match a.revision {
        None => revisions.last(),
        Some(n) => revisions.iter().find(|r| r.number == n),
    }
    .cloned()
    .ok_or_else(|| ApiError::field("anchor", "There is no such revision."))?;
    let side = a.side.clone().unwrap_or_else(|| "new".into());
    if side != "new" && side != "old" {
        return Err(ApiError::field("anchor", "The side is new or old."));
    }
    let end = a.end_line.unwrap_or(a.line);
    if a.line < 1 || end < a.line || end - a.line > 5_000 {
        return Err(ApiError::field(
            "anchor",
            "Give a line (from 1), and an end line after it.",
        ));
    }
    let path = code::clean_path(Some(&a.path))?;
    let Some(commit) = side_commit(&rev, &side) else {
        return Err(ApiError::field(
            "anchor",
            "This revision has no merge base to comment on.",
        ));
    };
    let p = path.clone();
    let lines = with_repo(state, repo, move |r| {
        Ok(code::text_at(r, oid(&commit)?, &p)?.map(|t| {
            let n = t.iter().filter(|b| **b == b'\n').count();
            if t.is_empty() || t.ends_with(b"\n") {
                n
            } else {
                n + 1
            }
        }))
    })
    .await?;
    match lines {
        None => Err(ApiError::field(
            "anchor",
            "That file is not in this revision, or is not text.",
        )),
        Some(n) if end as usize > n => Err(ApiError::field(
            "anchor",
            &format!("That file has {n} lines in this revision."),
        )),
        Some(_) => Ok(Anchor {
            revision: rev.number,
            path,
            side,
            line: a.line,
            end_line: end,
        }),
    }
}

/// Where each anchored thread is in the latest revision (`None`: outdated).
async fn positions(
    state: &AppState,
    repo: &Repo,
    revisions: &[Revision],
    cr: &ChangeRequest,
    anchored: Vec<(String, Anchor)>,
) -> ApiResult<HashMap<String, Option<Position>>> {
    let _ = cr;
    let Some(latest) = revisions.last().cloned() else {
        return Ok(HashMap::new());
    };
    let by_number: HashMap<i32, Revision> =
        revisions.iter().map(|r| (r.number, r.clone())).collect();
    let jobs: Vec<(String, Anchor, Option<String>, Option<String>)> = anchored
        .into_iter()
        .map(|(id, a)| {
            let from = by_number
                .get(&a.revision)
                .and_then(|r| side_commit(r, &a.side));
            let to = side_commit(&latest, &a.side);
            (id, a, from, to)
        })
        .collect();
    with_repo(state, repo, move |r| {
        let mut texts: HashMap<(String, String), Option<Vec<u8>>> = HashMap::new();
        let mut text =
            |r: &gix::Repository, sha: &str, path: &str| -> Result<Option<Vec<u8>>, CodeError> {
                let key = (sha.to_owned(), path.to_owned());
                if let Some(t) = texts.get(&key) {
                    return Ok(t.clone());
                }
                let t = code::text_at(r, oid(sha)?, path)?;
                texts.insert(key, t.clone());
                Ok(t)
            };
        let mut moves: HashMap<(String, String), code::PathMoves> = HashMap::new();
        let mut out = HashMap::new();
        for (id, a, from, to) in jobs {
            code::budget::check()?;
            let position = (|| -> Result<Option<Position>, CodeError> {
                let (Some(from), Some(to)) = (from, to) else {
                    return Ok(None);
                };
                if !r.has_object(oid(&from)?) || !r.has_object(oid(&to)?) {
                    return Ok(None);
                }
                let key = (from.clone(), to.clone());
                if !moves.contains_key(&key) {
                    moves.insert(key.clone(), code::path_moves(r, oid(&from)?, oid(&to)?)?);
                }
                let Some(path) = moves[&key].follow(&a.path) else {
                    return Ok(None);
                };
                let (Some(old), Some(new)) = (text(r, &from, &a.path)?, text(r, &to, &path)?)
                else {
                    return Ok(None);
                };
                Ok(
                    code::map_lines(&old, &new, a.line as u32, a.end_line as u32).map(
                        |(line, end)| Position {
                            path,
                            line: line as i32,
                            end_line: end as i32,
                        },
                    ),
                )
            })()?;
            out.insert(id, position);
        }
        Ok(out)
    })
    .await
}

async fn threads_of(
    state: &AppState,
    principal: &Principal,
    repo: &Repo,
    cr: &ChangeRequest,
) -> ApiResult<ThreadList> {
    let revisions = revisions_of(state, cr).await?;
    let comments = state.store.cr_comments(&cr.id).await?;
    let roots: Vec<&Comment> = comments.iter().filter(|c| c.thread_id.is_none()).collect();
    let anchored: Vec<(String, Anchor)> = roots
        .iter()
        .filter_map(|c| c.anchor.clone().map(|a| (c.id.clone(), a)))
        .collect();
    // Where threads are now reads the code: only for callers who may. Working it out may run
    // out of time on a vast change; the threads are still listed, without positions.
    let places = if reads_code(principal, repo) {
        match positions(state, repo, &revisions, cr, anchored).await {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::warn!(error = ?e, "working out comment positions failed");
                None
            }
        }
    } else {
        None
    };
    let positions_computed = places.is_some();
    let places = places.unwrap_or_default();
    let mut names = Names::new();
    let mut threads = Vec::new();
    for root in roots {
        let mut out = Vec::new();
        for c in comments
            .iter()
            .filter(|c| c.id == root.id || c.thread_id.as_deref() == Some(root.id.as_str()))
        {
            out.push(CommentOut {
                id: c.id.clone(),
                author: names.of(state, c.author_id.as_deref()).await?,
                body: c.body.clone(),
                deleted: c.deleted_at.is_some(),
                created_at: c.created_at,
                edited_at: c.edited_at,
                review: c.review_id.clone(),
                imported: super::change_requests::ImportedOut::new(
                    c.imported_author.as_deref(),
                    c.imported_from.as_deref(),
                ),
            });
        }
        let position = places.get(&root.id).cloned().flatten();
        threads.push(ThreadOut {
            id: root.id.clone(),
            outdated: positions_computed && root.anchor.is_some() && position.is_none(),
            anchor: root.anchor.as_ref().map(|a| AnchorOut {
                revision: a.revision,
                path: a.path.clone(),
                side: a.side.clone(),
                line: a.line,
                end_line: a.end_line,
            }),
            position,
            resolved: root.resolved_at.is_some(),
            resolved_by: names.of(state, root.resolved_by_id.as_deref()).await?,
            comments: out,
        });
    }
    Ok(ThreadList {
        threads,
        revision: revisions.last().map_or(0, |r| r.number),
        positions_computed,
    })
}

/// A request's threads: general and inline, with where each inline one is now.
#[utoipa::path(
    operation_id = "cr_comments_list",
    get,
    path = "/repos/{owner}/{repo}/crs/{number}/comments",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = ThreadList), (status = 404, body = ErrorBody))
)]
pub async fn list(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<ThreadList>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let cr = find(&state, &repo, number).await?;
    Ok(Json(threads_of(&state, &principal, &repo, &cr).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewCommentRequest {
    pub body: String,
    /// Lines of a file to anchor to; absent for a general comment.
    pub anchor: Option<AnchorIn>,
}

/// Starts a thread: general, or on lines of a file.
#[utoipa::path(
    operation_id = "cr_comments_create",
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/comments",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = NewCommentRequest,
    responses((status = 201, body = ThreadList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn create(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<NewCommentRequest>,
) -> ApiResult<(StatusCode, Json<ThreadList>)> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    check_body(&req.body)?;
    let anchor = match &req.anchor {
        Some(a) => {
            if !reads_code(&principal, &repo) {
                return Err(no_code_access());
            }
            let revisions = revisions_of(&state, &cr).await?;
            Some(anchor_for(&state, &repo, &revisions, a).await?)
        }
        None => None,
    };
    state
        .store
        .add_comment(
            NewComment {
                cr_id: &cr.id,
                author_id: &user.id,
                body: &req.body,
                thread_id: None,
                anchor,
            },
            |c| {
                vec![commented_event(
                    &repo,
                    &cr,
                    "created",
                    &c.id,
                    None,
                    &user.username,
                )]
            },
        )
        .await?;
    state.events.notify();
    Ok((
        StatusCode::CREATED,
        Json(threads_of(&state, &principal, &repo, &cr).await?),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ReplyRequest {
    pub body: String,
}

async fn thread_root(state: &AppState, cr: &ChangeRequest, id: &str) -> ApiResult<Comment> {
    let c = state
        .store
        .cr_comment(&cr.id, id)
        .await?
        .ok_or_else(|| ApiError::not_found("Comment not found."))?;
    match &c.thread_id {
        None => Ok(c),
        Some(root) => state
            .store
            .cr_comment(&cr.id, root)
            .await?
            .ok_or_else(|| ApiError::not_found("Comment not found.")),
    }
}

/// Replies in a thread (to any of its comments).
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/comments/{id}/replies",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("id" = String, Path)),
    request_body = ReplyRequest,
    responses((status = 201, body = ThreadList), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn reply(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, id)): Path<(String, String, i64, String)>,
    Json(req): Json<ReplyRequest>,
) -> ApiResult<(StatusCode, Json<ThreadList>)> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    check_body(&req.body)?;
    let root = thread_root(&state, &cr, &id).await?;
    state
        .store
        .add_comment(
            NewComment {
                cr_id: &cr.id,
                author_id: &user.id,
                body: &req.body,
                thread_id: Some(&root.id),
                anchor: None,
            },
            |c| {
                vec![commented_event(
                    &repo,
                    &cr,
                    "created",
                    &c.id,
                    Some(&root.id),
                    &user.username,
                )]
            },
        )
        .await?;
    state.events.notify();
    Ok((
        StatusCode::CREATED,
        Json(threads_of(&state, &principal, &repo, &cr).await?),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct EditCommentRequest {
    pub body: String,
}

/// Edits your comment.
#[utoipa::path(
    patch,
    path = "/repos/{owner}/{repo}/crs/{number}/comments/{id}",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("id" = String, Path)),
    request_body = EditCommentRequest,
    responses((status = 200, body = ThreadList), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn edit(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, id)): Path<(String, String, i64, String)>,
    Json(req): Json<EditCommentRequest>,
) -> ApiResult<Json<ThreadList>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    check_body(&req.body)?;
    let c = state
        .store
        .cr_comment(&cr.id, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("Comment not found."))?;
    if c.author_id.as_deref() != Some(user.id.as_str()) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only its author can edit a comment.",
        ));
    }
    let thread = c.thread_id.clone();
    if !state
        .store
        .edit_comment(
            &cr.id,
            &c.id,
            &user.id,
            &req.body,
            vec![commented_event(
                &repo,
                &cr,
                "edited",
                &c.id,
                thread.as_deref(),
                &user.username,
            )],
        )
        .await?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "comment_deleted",
            "That comment was deleted.",
        ));
    }
    Ok(Json(threads_of(&state, &principal, &repo, &cr).await?))
}

/// Deletes a comment (its author, or the repository's admins). Its place in the thread stays.
#[utoipa::path(
    operation_id = "cr_comments_delete",
    delete,
    path = "/repos/{owner}/{repo}/crs/{number}/comments/{id}",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("id" = String, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub async fn delete(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, id)): Path<(String, String, i64, String)>,
) -> ApiResult<StatusCode> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    let c = state
        .store
        .cr_comment(&cr.id, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("Comment not found."))?;
    let admin = permit(&principal, Action::Admin, &Resource::Repo(&repo)).is_ok();
    if c.author_id.as_deref() != Some(user.id.as_str()) && !admin {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only its author or the repository's admins can delete a comment.",
        ));
    }
    if state
        .store
        .delete_comment(
            &cr.id,
            &c.id,
            &user.id,
            vec![commented_event(
                &repo,
                &cr,
                "deleted",
                &c.id,
                c.thread_id.as_deref(),
                &user.username,
            )],
        )
        .await?
    {
        state.events.notify();
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn set_resolved(
    state: AppState,
    principal: Principal,
    owner: String,
    name: String,
    number: i64,
    id: String,
    resolved: bool,
) -> ApiResult<Json<ThreadList>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    let root = thread_root(&state, &cr, &id).await?;
    let writer = permit(
        &principal,
        Action::Write(Area::ChangeRequests),
        &Resource::Repo(&repo),
    )
    .is_ok();
    let own = root.author_id.as_deref() == Some(user.id.as_str())
        || cr.author_id.as_deref() == Some(user.id.as_str());
    if !writer && !own {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the thread's author, the change request's author and its reviewers with write access can resolve it.",
        ));
    }
    if state
        .store
        .set_resolved(
            &cr.id,
            &root.id,
            &user.id,
            resolved,
            vec![commented_event(
                &repo,
                &cr,
                if resolved { "resolved" } else { "unresolved" },
                &root.id,
                None,
                &user.username,
            )],
        )
        .await?
    {
        state.events.notify();
    }
    Ok(Json(threads_of(&state, &principal, &repo, &cr).await?))
}

/// Resolves a thread.
#[utoipa::path(
    operation_id = "cr_comments_resolve",
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/comments/{id}/resolve",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("id" = String, Path)),
    responses((status = 200, body = ThreadList), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub async fn resolve(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, id)): Path<(String, String, i64, String)>,
) -> ApiResult<Json<ThreadList>> {
    set_resolved(state, principal, owner, name, number, id, true).await
}

/// Reopens a resolved thread.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/comments/{id}/unresolve",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("id" = String, Path)),
    responses((status = 200, body = ThreadList), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub async fn unresolve(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, id)): Path<(String, String, i64, String)>,
) -> ApiResult<Json<ThreadList>> {
    set_resolved(state, principal, owner, name, number, id, false).await
}

#[derive(Deserialize, ToSchema)]
pub struct ReviewComment {
    pub body: String,
    pub anchor: AnchorIn,
}

#[derive(Deserialize, ToSchema)]
pub struct NewReviewRequest {
    /// `approve`, `request_changes` or `comment`
    pub verdict: String,
    #[serde(default)]
    pub body: String,
    /// Inline comments that go with it, each starting a thread.
    #[serde(default)]
    pub comments: Vec<ReviewComment>,
}

async fn reviews_of(state: &AppState, cr: &ChangeRequest) -> ApiResult<ReviewList> {
    let latest = state
        .store
        .cr_revisions(&cr.id)
        .await?
        .last()
        .map_or(0, |r| r.number);
    let comments = state.store.cr_comments(&cr.id).await?;
    let mut names = Names::new();
    let mut items = Vec::new();
    for r in state.store.cr_reviews(&cr.id).await? {
        items.push(ReviewOut {
            author: names.of(state, r.author_id.as_deref()).await?,
            imported: super::change_requests::ImportedOut::new(
                r.imported_author.as_deref(),
                r.imported_from.as_deref(),
            ),
            stale: r.revision < latest,
            threads: comments
                .iter()
                .filter(|c| c.review_id.as_deref() == Some(r.id.as_str()))
                .map(|c| c.id.clone())
                .collect(),
            id: r.id,
            verdict: r.verdict,
            body: r.body,
            revision: r.revision,
            created_at: r.created_at,
        });
    }
    Ok(ReviewList { items })
}

/// Reviews the latest revision: approve, request changes or just comment, with inline
/// comments. The request's author may only comment.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/crs/{number}/reviews",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = NewReviewRequest,
    responses((status = 201, body = ReviewList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, description = "`change_request_closed`: merged and closed requests take comments, not verdicts", body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn review(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    Json(req): Json<NewReviewRequest>,
) -> ApiResult<(StatusCode, Json<ReviewList>)> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let user = may_take_part(&principal, &repo)?;
    let cr = find(&state, &repo, number).await?;
    if !["approve", "request_changes", "comment"].contains(&req.verdict.as_str()) {
        return Err(ApiError::field(
            "verdict",
            "Use approve, request_changes or comment.",
        ));
    }
    if req.verdict != "comment" {
        if cr.author_id.as_deref() == Some(user.id.as_str()) {
            return Err(ApiError::field(
                "verdict",
                "You cannot approve or request changes on your own change request; comment instead.",
            ));
        }
        if !cr.state.is_open() {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "change_request_closed",
                "This change request is no longer open: comment on it instead.",
            ));
        }
    }
    if req.verdict != "approve" && req.body.trim().is_empty() && req.comments.is_empty() {
        return Err(ApiError::field("body", "Say what you think."));
    }
    if req.body.chars().count() > MAX_BODY {
        return Err(ApiError::field("body", "Up to 65,536 characters."));
    }
    if req.comments.len() > 200 {
        return Err(ApiError::field(
            "comments",
            "Up to 200 comments in one review.",
        ));
    }
    if !req.comments.is_empty() && !reads_code(&principal, &repo) {
        return Err(no_code_access());
    }
    let revisions = revisions_of(&state, &cr).await?;
    let latest = revisions
        .last()
        .cloned()
        .ok_or_else(|| ApiError::not_found("This change request has no revisions."))?;
    let mut comments = Vec::new();
    for c in &req.comments {
        check_body(&c.body)?;
        let mut a = c.anchor.clone();
        // A review is of the latest revision; its comments too, unless they say otherwise.
        if a.revision.is_none() {
            a.revision = Some(latest.number);
        }
        comments.push((
            c.body.clone(),
            anchor_for(&state, &repo, &revisions, &a).await?,
        ));
    }
    let event = Event::ChangeRequestReviewed {
        repo: repo.slug(),
        number: cr.number as u64,
        verdict: req.verdict.clone(),
        author: user.username.clone(),
    };
    state
        .store
        .add_review(
            NewReview {
                cr_id: &cr.id,
                author_id: &user.id,
                verdict: &req.verdict,
                body: &req.body,
                revision: latest.number,
                head_sha: &latest.head_sha,
                comments,
            },
            vec![NewEvent {
                kind: event.kind().to_owned(),
                repo_id: Some(repo.id.clone()),
                payload: serde_json::to_string(&event).expect("event serialises"),
            }],
        )
        .await?;
    state.events.notify();
    Ok((StatusCode::CREATED, Json(reviews_of(&state, &cr).await?)))
}

/// A request's reviews, oldest first.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/crs/{number}/reviews",
    tag = "change_requests",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = ReviewList), (status = 404, body = ErrorBody))
)]
pub async fn reviews(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<ReviewList>> {
    let repo = load(
        &state,
        &principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let cr = find(&state, &repo, number).await?;
    Ok(Json(reviews_of(&state, &cr).await?))
}
