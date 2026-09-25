//! Change requests imported from another forge (HAL-1594): a GitHub pull request, its state,
//! dates and conversation, recorded as a change request of the same number.
//!
//! Imported rows carry where they came from (`imported_from`, unique, so importing again updates
//! instead of duplicating) and who wrote them there (`imported_author`, `github:<login>`: those
//! people have no account here). Timeline entries carry the same in their data
//! (`imported_actor`). Nothing here emits live events: importing history is not news.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait,
    sea_query::Expr,
};

use crate::{
    Error, Store,
    entity::{change_requests, cr_comments, cr_events, cr_reviews, cr_revisions},
    new_id,
};

/// One pull request to import.
#[derive(Debug, Clone)]
pub struct ImportedCr {
    pub number: i64,
    /// Its page on the forge it came from: what makes importing it again an update.
    pub source_url: String,
    /// `github:<login>`.
    pub author: String,
    pub title: String,
    pub body: String,
    /// `open`, `draft`, `closed` or `merged`.
    pub state: String,
    pub base_ref: String,
    pub head_ref: String,
    pub base_sha: String,
    pub head_sha: String,
    pub merge_base_sha: String,
    pub merge_sha: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub merged_at: Option<DateTime<Utc>>,
    /// `github:<login>`.
    pub merged_by: Option<String>,
    pub comments: Vec<ImportedComment>,
    pub reviews: Vec<ImportedReview>,
}

/// A comment: on the conversation, or (with `path`) on a line of the diff.
#[derive(Debug, Clone)]
pub struct ImportedComment {
    pub source_url: String,
    pub author: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
    /// The review it was part of (its `source_url`).
    pub review: Option<String>,
    /// The comment it answers (its `source_url`): the reply joins that comment's thread.
    pub in_reply_to: Option<String>,
    pub path: Option<String>,
    /// `new` (the head's side) or `old` (the merge base's).
    pub side: Option<String>,
    pub line: Option<i32>,
    pub start_line: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct ImportedReview {
    pub source_url: String,
    pub author: String,
    /// `approve`, `request_changes` or `comment`.
    pub verdict: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

/// What one import did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// A new change request (false: one imported before, brought up to date).
    pub created: bool,
    pub comments_added: usize,
    pub reviews_added: usize,
}

impl Store {
    /// Records `cr` in `repo_id`: a new change request with its number, first revision, opened,
    /// closed or merged timeline entries, reviews and comments; or, imported before, its title,
    /// body, state and dates brought up to date and the reviews and comments it did not have yet
    /// added. `Err(ChangeRequestExists(n))` if the number belongs to a change request that was
    /// not imported from this source.
    pub async fn import_change_request(
        &self,
        repo_id: &str,
        cr: &ImportedCr,
    ) -> Result<ImportReport, Error> {
        let txn = self.db.begin().await?;
        let mut report = ImportReport::default();
        let existing = change_requests::Entity::find()
            .filter(change_requests::Column::RepoId.eq(repo_id))
            .filter(change_requests::Column::ImportedFrom.eq(cr.source_url.as_str()))
            .one(&txn)
            .await?;
        let cr_id = match existing {
            Some(m) => {
                change_requests::Entity::update_many()
                    .col_expr(
                        change_requests::Column::Title,
                        Expr::value(cr.title.as_str()),
                    )
                    .col_expr(change_requests::Column::Body, Expr::value(cr.body.as_str()))
                    .col_expr(
                        change_requests::Column::State,
                        Expr::value(cr.state.as_str()),
                    )
                    .col_expr(change_requests::Column::ClosedAt, Expr::value(cr.closed_at))
                    .col_expr(change_requests::Column::MergedAt, Expr::value(cr.merged_at))
                    .col_expr(
                        change_requests::Column::MergeSha,
                        Expr::value(cr.merge_sha.clone()),
                    )
                    .col_expr(
                        change_requests::Column::UpdatedAt,
                        Expr::value(cr.updated_at),
                    )
                    .filter(change_requests::Column::Id.eq(m.id.as_str()))
                    .exec(&txn)
                    .await?;
                m.id
            }
            None => {
                let taken = change_requests::Entity::find()
                    .filter(change_requests::Column::RepoId.eq(repo_id))
                    .filter(change_requests::Column::Number.eq(cr.number))
                    .one(&txn)
                    .await?;
                if taken.is_some() {
                    return Err(Error::ChangeRequestExists(cr.number));
                }
                let id = new_id();
                change_requests::ActiveModel {
                    id: Set(id.clone()),
                    repo_id: Set(repo_id.to_owned()),
                    number: Set(cr.number),
                    title: Set(cr.title.clone()),
                    body: Set(cr.body.clone()),
                    author_id: Set(None),
                    base_ref: Set(cr.base_ref.clone()),
                    head_ref: Set(cr.head_ref.clone()),
                    state: Set(cr.state.clone()),
                    base_sha: Set(cr.base_sha.clone()),
                    head_sha: Set(cr.head_sha.clone()),
                    merge_base_sha: Set(cr.merge_base_sha.clone()),
                    // Its branch lives on the forge it came from; its commits are here.
                    head_deleted: Set(cr.state != "open" && cr.state != "draft"),
                    created_at: Set(cr.created_at),
                    updated_at: Set(cr.updated_at),
                    closed_at: Set(cr.closed_at),
                    merged_at: Set(cr.merged_at),
                    merged_by_id: Set(None),
                    merge_sha: Set(cr.merge_sha.clone()),
                    mergeable: Set("unknown".into()),
                    conflicts: Set("[]".into()),
                    mergeable_head: Set(None),
                    mergeable_base: Set(None),
                    mergeable_at: Set(None),
                    merged_change_base: Set(cr
                        .merge_sha
                        .as_ref()
                        .map(|_| cr.merge_base_sha.clone())),
                    merged_change_tip: Set(cr.merge_sha.as_ref().map(|_| cr.head_sha.clone())),
                    auto_merge_method: Set(None),
                    auto_merge_delete_branch: Set(false),
                    auto_merge_title: Set(None),
                    auto_merge_message: Set(None),
                    auto_merge_by_id: Set(None),
                    auto_merge_at: Set(None),
                    imported_from: Set(Some(cr.source_url.clone())),
                    imported_author: Set(Some(cr.author.clone())),
                }
                .insert(&txn)
                .await?;
                cr_revisions::ActiveModel {
                    id: Set(new_id()),
                    cr_id: Set(id.clone()),
                    number: Set(1),
                    head_sha: Set(cr.head_sha.clone()),
                    base_sha: Set(cr.base_sha.clone()),
                    merge_base_sha: Set(cr.merge_base_sha.clone()),
                    pusher_id: Set(None),
                    forced: Set(false),
                    source: Set(format!("import:{}", cr.source_url)),
                    created_at: Set(cr.created_at),
                }
                .insert(&txn)
                .await?;
                let event =
                    |kind: &str, actor: &str, at: DateTime<Utc>, data: serde_json::Value| {
                        let mut data = data;
                        data["imported_actor"] = actor.into();
                        cr_events::ActiveModel {
                            id: Set(new_id()),
                            cr_id: Set(id.clone()),
                            kind: Set(kind.to_owned()),
                            actor_id: Set(None),
                            data: Set(data.to_string()),
                            created_at: Set(at),
                        }
                    };
                event(
                    "opened",
                    &cr.author,
                    cr.created_at,
                    serde_json::json!({ "head": cr.head_ref, "base": cr.base_ref, "draft": cr.state == "draft", "imported_from": cr.source_url }),
                )
                .insert(&txn)
                .await?;
                match (cr.state.as_str(), cr.merged_at, cr.closed_at) {
                    ("merged", Some(at), _) => {
                        event(
                            "merged",
                            cr.merged_by.as_deref().unwrap_or(&cr.author),
                            at,
                            serde_json::json!({ "sha": cr.merge_sha }),
                        )
                        .insert(&txn)
                        .await?;
                    }
                    ("closed", _, Some(at)) => {
                        event("closed", &cr.author, at, serde_json::json!({}))
                            .insert(&txn)
                            .await?;
                    }
                    _ => {}
                }
                report.created = true;
                id
            }
        };

        // Reviews first: a line comment may belong to one.
        let mut review_ids = std::collections::HashMap::new();
        for r in cr_reviews::Entity::find()
            .filter(cr_reviews::Column::CrId.eq(cr_id.as_str()))
            .all(&txn)
            .await?
        {
            if let Some(src) = r.imported_from {
                review_ids.insert(src, r.id);
            }
        }
        for r in &cr.reviews {
            if review_ids.contains_key(&r.source_url) {
                continue;
            }
            let id = new_id();
            cr_reviews::ActiveModel {
                id: Set(id.clone()),
                cr_id: Set(cr_id.clone()),
                author_id: Set(None),
                verdict: Set(r.verdict.clone()),
                body: Set(r.body.clone()),
                revision: Set(1),
                head_sha: Set(cr.head_sha.clone()),
                created_at: Set(r.created_at),
                imported_from: Set(Some(r.source_url.clone())),
                imported_author: Set(Some(r.author.clone())),
            }
            .insert(&txn)
            .await?;
            review_ids.insert(r.source_url.clone(), id);
            report.reviews_added += 1;
        }

        let mut comment_ids = std::collections::HashMap::new();
        for c in cr_comments::Entity::find()
            .filter(cr_comments::Column::CrId.eq(cr_id.as_str()))
            .order_by_asc(cr_comments::Column::CreatedAt)
            .all(&txn)
            .await?
        {
            if let Some(src) = c.imported_from {
                comment_ids.insert(src, (c.id, c.thread_id));
            }
        }
        // Oldest first, so a reply finds the comment it answers.
        let mut comments: Vec<&ImportedComment> = cr.comments.iter().collect();
        comments.sort_by_key(|c| c.created_at);
        for c in comments {
            if comment_ids.contains_key(&c.source_url) {
                continue;
            }
            // A reply joins the thread of the comment it answers (that comment's own thread, or
            // the comment itself when it started one).
            let thread = c.in_reply_to.as_ref().and_then(|p| {
                comment_ids
                    .get(p)
                    .map(|(id, thread)| thread.clone().unwrap_or_else(|| id.clone()))
            });
            let anchored = c.path.is_some() && c.line.is_some();
            let id = new_id();
            cr_comments::ActiveModel {
                id: Set(id.clone()),
                cr_id: Set(cr_id.clone()),
                thread_id: Set(thread.clone()),
                author_id: Set(None),
                body: Set(c.body.clone()),
                review_id: Set(c.review.as_ref().and_then(|r| review_ids.get(r).cloned())),
                revision: Set(anchored.then_some(1)),
                path: Set(if anchored { c.path.clone() } else { None }),
                side: Set(if anchored {
                    Some(c.side.clone().unwrap_or_else(|| "new".into()))
                } else {
                    None
                }),
                line: Set(if anchored {
                    c.start_line.or(c.line)
                } else {
                    None
                }),
                end_line: Set(if anchored { c.line } else { None }),
                resolved_at: Set(None),
                resolved_by_id: Set(None),
                edited_at: Set(None),
                deleted_at: Set(None),
                created_at: Set(c.created_at),
                imported_from: Set(Some(c.source_url.clone())),
                imported_author: Set(Some(c.author.clone())),
            }
            .insert(&txn)
            .await?;
            comment_ids.insert(c.source_url.clone(), (id, thread));
            report.comments_added += 1;
        }
        txn.commit().await?;
        Ok(report)
    }
}
