//! Comments and reviews on change requests (HAL-1436).
//!
//! A comment, a reply, a resolution and a review each add a timeline entry and their outbox
//! events in the same transaction as the row.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait, sea_query::Expr,
};

use crate::{
    Error, NewEvent, Store,
    entity::{cr_comments, cr_events, cr_reviews},
    new_id,
};

/// Where an inline comment was written: lines of a file in a revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub revision: i32,
    pub path: String,
    /// `new` (the head's version of the file) or `old` (the merge base's).
    pub side: String,
    pub line: i32,
    pub end_line: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub cr_id: String,
    /// The thread's first comment; `None` for that comment itself.
    pub thread_id: Option<String>,
    pub author_id: Option<String>,
    pub body: String,
    pub review_id: Option<String>,
    pub anchor: Option<Anchor>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub resolved_by_id: Option<String>,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// Imported from another forge: its URL there, and who wrote it (`github:<login>`).
    pub imported_from: Option<String>,
    pub imported_author: Option<String>,
}

fn comment(m: cr_comments::Model) -> Comment {
    let anchor = match (m.revision, m.path, m.side, m.line, m.end_line) {
        (Some(revision), Some(path), Some(side), Some(line), Some(end_line)) => Some(Anchor {
            revision,
            path,
            side,
            line,
            end_line,
        }),
        _ => None,
    };
    Comment {
        id: m.id,
        cr_id: m.cr_id,
        thread_id: m.thread_id,
        author_id: m.author_id,
        body: m.body,
        review_id: m.review_id,
        anchor,
        resolved_at: m.resolved_at,
        resolved_by_id: m.resolved_by_id,
        edited_at: m.edited_at,
        deleted_at: m.deleted_at,
        created_at: m.created_at,
        imported_from: m.imported_from,
        imported_author: m.imported_author,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub id: String,
    pub cr_id: String,
    pub author_id: Option<String>,
    /// `approve`, `request_changes` or `comment`
    pub verdict: String,
    pub body: String,
    pub revision: i32,
    pub head_sha: String,
    pub created_at: DateTime<Utc>,
    pub imported_from: Option<String>,
    pub imported_author: Option<String>,
}

fn review(m: cr_reviews::Model) -> Review {
    Review {
        id: m.id,
        cr_id: m.cr_id,
        author_id: m.author_id,
        verdict: m.verdict,
        body: m.body,
        revision: m.revision,
        head_sha: m.head_sha,
        created_at: m.created_at,
        imported_from: m.imported_from,
        imported_author: m.imported_author,
    }
}

/// A new comment: a thread's first (with or without an anchor), or a reply.
pub struct NewComment<'a> {
    pub cr_id: &'a str,
    pub author_id: &'a str,
    pub body: &'a str,
    pub thread_id: Option<&'a str>,
    pub anchor: Option<Anchor>,
}

/// A review with its inline comments, all at once.
pub struct NewReview<'a> {
    pub cr_id: &'a str,
    pub author_id: &'a str,
    pub verdict: &'a str,
    pub body: &'a str,
    pub revision: i32,
    pub head_sha: &'a str,
    pub comments: Vec<(String, Anchor)>,
}

async fn insert_comment(
    txn: &DatabaseTransaction,
    c: &NewComment<'_>,
    review_id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<cr_comments::Model, sea_orm::DbErr> {
    let a = c.anchor.clone();
    cr_comments::ActiveModel {
        id: Set(new_id()),
        cr_id: Set(c.cr_id.to_owned()),
        thread_id: Set(c.thread_id.map(str::to_owned)),
        author_id: Set(Some(c.author_id.to_owned())),
        body: Set(c.body.to_owned()),
        review_id: Set(review_id.map(str::to_owned)),
        revision: Set(a.as_ref().map(|a| a.revision)),
        path: Set(a.as_ref().map(|a| a.path.clone())),
        side: Set(a.as_ref().map(|a| a.side.clone())),
        line: Set(a.as_ref().map(|a| a.line)),
        end_line: Set(a.as_ref().map(|a| a.end_line)),
        resolved_at: Set(None),
        resolved_by_id: Set(None),
        edited_at: Set(None),
        deleted_at: Set(None),
        created_at: Set(now),
        imported_from: Set(None),
        imported_author: Set(None),
    }
    .insert(txn)
    .await
}

async fn timeline(
    txn: &DatabaseTransaction,
    cr_id: &str,
    kind: &str,
    actor_id: &str,
    data: serde_json::Value,
    now: DateTime<Utc>,
) -> Result<(), sea_orm::DbErr> {
    cr_events::ActiveModel {
        id: Set(new_id()),
        cr_id: Set(cr_id.to_owned()),
        kind: Set(kind.to_owned()),
        actor_id: Set(Some(actor_id.to_owned())),
        data: Set(data.to_string()),
        created_at: Set(now),
    }
    .insert(txn)
    .await?;
    Ok(())
}

impl Store {
    /// Adds a comment (a new thread, or a reply), its timeline entry and `events`.
    pub async fn add_comment(
        &self,
        c: NewComment<'_>,
        events: impl FnOnce(&Comment) -> Vec<NewEvent>,
    ) -> Result<Comment, Error> {
        let txn = self.db.begin().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let m = insert_comment(&txn, &c, None, now).await?;
        timeline(
            &txn,
            c.cr_id,
            if c.thread_id.is_some() { "replied" } else { "commented" },
            c.author_id,
            serde_json::json!({ "comment": m.id, "thread": c.thread_id, "path": c.anchor.as_ref().map(|a| &a.path) }),
            now,
        )
        .await?;
        let made = comment(m);
        Self::insert_events(&txn, events(&made)).await?;
        txn.commit().await?;
        Ok(made)
    }

    /// Adds a review and its inline comments, one timeline entry and `events`, at once.
    pub async fn add_review(
        &self,
        r: NewReview<'_>,
        events: Vec<NewEvent>,
    ) -> Result<(Review, Vec<Comment>), Error> {
        let txn = self.db.begin().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let rm = cr_reviews::ActiveModel {
            id: Set(new_id()),
            cr_id: Set(r.cr_id.to_owned()),
            author_id: Set(Some(r.author_id.to_owned())),
            verdict: Set(r.verdict.to_owned()),
            body: Set(r.body.to_owned()),
            revision: Set(r.revision),
            head_sha: Set(r.head_sha.to_owned()),
            created_at: Set(now),
            imported_from: Set(None),
            imported_author: Set(None),
        }
        .insert(&txn)
        .await?;
        let mut comments = Vec::new();
        for (body, anchor) in &r.comments {
            let m = insert_comment(
                &txn,
                &NewComment {
                    cr_id: r.cr_id,
                    author_id: r.author_id,
                    body,
                    thread_id: None,
                    anchor: Some(anchor.clone()),
                },
                Some(&rm.id),
                now,
            )
            .await?;
            comments.push(comment(m));
        }
        timeline(
            &txn,
            r.cr_id,
            "reviewed",
            r.author_id,
            serde_json::json!({ "review": rm.id, "verdict": r.verdict, "revision": r.revision, "comments": comments.len() }),
            now,
        )
        .await?;
        Self::insert_events(&txn, events).await?;
        txn.commit().await?;
        Ok((review(rm), comments))
    }

    /// A request's comments, oldest first.
    pub async fn cr_comments(&self, cr_id: &str) -> Result<Vec<Comment>, Error> {
        Ok(cr_comments::Entity::find()
            .filter(cr_comments::Column::CrId.eq(cr_id))
            .order_by_asc(cr_comments::Column::CreatedAt)
            .order_by_asc(cr_comments::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(comment)
            .collect())
    }

    pub async fn cr_comment(&self, cr_id: &str, id: &str) -> Result<Option<Comment>, Error> {
        Ok(cr_comments::Entity::find_by_id(id.to_owned())
            .filter(cr_comments::Column::CrId.eq(cr_id))
            .one(&self.db)
            .await?
            .map(comment))
    }

    /// A request's reviews, oldest first.
    pub async fn cr_reviews(&self, cr_id: &str) -> Result<Vec<Review>, Error> {
        Ok(cr_reviews::Entity::find()
            .filter(cr_reviews::Column::CrId.eq(cr_id))
            .order_by_asc(cr_reviews::Column::CreatedAt)
            .order_by_asc(cr_reviews::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(review)
            .collect())
    }

    /// Replaces a live comment's text, with a timeline entry and `events`. Whether it changed.
    pub async fn edit_comment(
        &self,
        cr_id: &str,
        id: &str,
        actor_id: &str,
        body: &str,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        self.change_comment(cr_id, id, actor_id, Some(body), events)
            .await
    }

    /// Deletes a comment (its text goes, its place in the thread stays), with a timeline entry
    /// and `events`. Whether it changed.
    pub async fn delete_comment(
        &self,
        cr_id: &str,
        id: &str,
        actor_id: &str,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        self.change_comment(cr_id, id, actor_id, None, events).await
    }

    async fn change_comment(
        &self,
        cr_id: &str,
        id: &str,
        actor_id: &str,
        body: Option<&str>,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.db.begin().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let mut q = cr_comments::Entity::update_many()
            .filter(cr_comments::Column::Id.eq(id))
            .filter(cr_comments::Column::CrId.eq(cr_id))
            .filter(cr_comments::Column::DeletedAt.is_null());
        q = match body {
            Some(b) => q
                .col_expr(cr_comments::Column::Body, Expr::value(b))
                .col_expr(cr_comments::Column::EditedAt, Expr::value(now)),
            None => q
                .col_expr(cr_comments::Column::Body, Expr::value(""))
                .col_expr(cr_comments::Column::DeletedAt, Expr::value(now)),
        };
        let changed = q.exec(&txn).await?.rows_affected == 1;
        if changed {
            timeline(
                &txn,
                cr_id,
                if body.is_some() {
                    "comment_edited"
                } else {
                    "comment_deleted"
                },
                actor_id,
                serde_json::json!({ "comment": id }),
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(changed)
    }

    /// Resolves or reopens a thread (by its first comment), with a timeline entry and
    /// `events`. Whether it changed.
    pub async fn set_resolved(
        &self,
        cr_id: &str,
        thread_id: &str,
        actor_id: &str,
        resolved: bool,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.db.begin().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let mut q = cr_comments::Entity::update_many()
            .filter(cr_comments::Column::Id.eq(thread_id))
            .filter(cr_comments::Column::CrId.eq(cr_id))
            .filter(cr_comments::Column::ThreadId.is_null());
        q = if resolved {
            q.col_expr(cr_comments::Column::ResolvedAt, Expr::value(now))
                .col_expr(cr_comments::Column::ResolvedById, Expr::value(actor_id))
                .filter(cr_comments::Column::ResolvedAt.is_null())
        } else {
            q.col_expr(
                cr_comments::Column::ResolvedAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(
                cr_comments::Column::ResolvedById,
                Expr::value(Option::<String>::None),
            )
            .filter(cr_comments::Column::ResolvedAt.is_not_null())
        };
        let changed = q.exec(&txn).await?.rows_affected == 1;
        if changed {
            timeline(
                &txn,
                cr_id,
                if resolved { "resolved" } else { "unresolved" },
                actor_id,
                serde_json::json!({ "thread": thread_id }),
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(changed)
    }
}
