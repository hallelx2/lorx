//! Change requests (HAL-1435): the requests, their revisions and their timelines.
//!
//! Every change that other parts of Lorx react to writes its outbox event in the same
//! transaction (the caller builds the events; the store makes them atomic with the rows).

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseTransaction, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, SqlErr,
    sea_query::{Expr, ExprTrait, Func},
};

use crate::{
    Error, NewEvent, Store,
    entity::{change_requests, cr_events, cr_revisions},
    new_id,
};

/// Where a change request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrState {
    Open,
    /// Open, but not ready for review.
    Draft,
    Merged,
    Closed,
}

impl CrState {
    pub fn as_str(self) -> &'static str {
        match self {
            CrState::Open => "open",
            CrState::Draft => "draft",
            CrState::Merged => "merged",
            CrState::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(CrState::Open),
            "draft" => Some(CrState::Draft),
            "merged" => Some(CrState::Merged),
            "closed" => Some(CrState::Closed),
            _ => None,
        }
    }

    /// Open or draft: still waiting to be merged or closed.
    pub fn is_open(self) -> bool {
        matches!(self, CrState::Open | CrState::Draft)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRequest {
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub body: String,
    pub author_id: Option<String>,
    pub base_ref: String,
    pub head_ref: String,
    pub state: CrState,
    pub base_sha: String,
    pub head_sha: String,
    pub merge_base_sha: String,
    /// The head branch was deleted while the request was open.
    pub head_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub merged_at: Option<DateTime<Utc>>,
    pub merged_by_id: Option<String>,
    pub merge_sha: Option<String>,
    /// What the merge brought into the base: the diff from the first to the second.
    pub merged_change: Option<(String, String)>,
    pub mergeability: Mergeability,
    /// Armed to merge itself once everything required of it passes.
    pub auto_merge: Option<AutoMerge>,
    /// Imported from another forge: its URL there, and who opened it (`github:<login>`).
    pub imported_from: Option<String>,
    pub imported_author: Option<String>,
}

/// How an armed request is to merge, and who armed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoMerge {
    /// `merge`, `squash` or `rebase`.
    pub method: String,
    pub delete_branch: bool,
    pub commit_title: Option<String>,
    pub commit_message: Option<String>,
    /// Who armed it: it merges as them, with their access when it runs.
    pub by_id: String,
    pub at: DateTime<Utc>,
}

/// Whether a request merges cleanly, as last worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mergeability {
    /// `unknown` (not worked out for the current head and base yet), `clean`, `conflicts` or
    /// `unrelated` (no common history).
    pub state: String,
    /// The files that conflict.
    pub conflicts: Vec<String>,
    pub head_sha: Option<String>,
    pub base_sha: Option<String>,
    pub at: Option<DateTime<Utc>>,
}

fn cr(m: change_requests::Model) -> ChangeRequest {
    // A result for another head or base is no result.
    let current = m.mergeable_head.as_deref() == Some(m.head_sha.as_str())
        && m.mergeable_base.as_deref() == Some(m.base_sha.as_str());
    ChangeRequest {
        state: CrState::parse(&m.state).unwrap_or(CrState::Closed),
        id: m.id,
        repo_id: m.repo_id,
        number: m.number,
        title: m.title,
        body: m.body,
        author_id: m.author_id,
        base_ref: m.base_ref,
        head_ref: m.head_ref,
        base_sha: m.base_sha,
        head_sha: m.head_sha,
        merge_base_sha: m.merge_base_sha,
        head_deleted: m.head_deleted,
        created_at: m.created_at,
        updated_at: m.updated_at,
        closed_at: m.closed_at,
        merged_at: m.merged_at,
        merged_by_id: m.merged_by_id,
        merge_sha: m.merge_sha,
        merged_change: m.merged_change_base.zip(m.merged_change_tip),
        imported_from: m.imported_from,
        imported_author: m.imported_author,
        auto_merge: match (m.auto_merge_method, m.auto_merge_by_id, m.auto_merge_at) {
            (Some(method), Some(by_id), Some(at)) => Some(AutoMerge {
                method,
                delete_branch: m.auto_merge_delete_branch,
                commit_title: m.auto_merge_title,
                commit_message: m.auto_merge_message,
                by_id,
                at,
            }),
            _ => None,
        },
        mergeability: Mergeability {
            state: if current {
                m.mergeable
            } else {
                "unknown".into()
            },
            conflicts: serde_json::from_str(&m.conflicts).unwrap_or_default(),
            head_sha: m.mergeable_head,
            base_sha: m.mergeable_base,
            at: m.mergeable_at,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub id: String,
    pub cr_id: String,
    pub number: i32,
    pub head_sha: String,
    pub base_sha: String,
    pub merge_base_sha: String,
    pub pusher_id: Option<String>,
    pub forced: bool,
    pub created_at: DateTime<Utc>,
}

fn revision(m: cr_revisions::Model) -> Revision {
    Revision {
        id: m.id,
        cr_id: m.cr_id,
        number: m.number,
        head_sha: m.head_sha,
        base_sha: m.base_sha,
        merge_base_sha: m.merge_base_sha,
        pusher_id: m.pusher_id,
        forced: m.forced,
        created_at: m.created_at,
    }
}

/// One entry of a request's timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrEvent {
    pub id: String,
    /// `opened`, `revision`, `retitled`, `edited`, `ready`, `draft`, `base_changed`, `closed`,
    /// `reopened`, `merged`, `head_deleted`, `head_restored`
    pub kind: String,
    pub actor_id: Option<String>,
    /// JSON with what changed.
    pub data: String,
    pub created_at: DateTime<Utc>,
}

pub struct NewChangeRequest<'a> {
    pub repo_id: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub author_id: &'a str,
    pub base_ref: &'a str,
    pub head_ref: &'a str,
    pub draft: bool,
    pub base_sha: &'a str,
    pub head_sha: &'a str,
    pub merge_base_sha: &'a str,
}

/// A new state of the head (or base), from a push.
pub struct NewRevision<'a> {
    pub head_sha: &'a str,
    pub base_sha: &'a str,
    pub merge_base_sha: &'a str,
    pub pusher_id: Option<&'a str>,
    pub forced: bool,
    /// What caused it (the push event's id): one revision per cause, however often handled.
    pub source: &'a str,
}

/// How to list requests.
#[derive(Debug, Clone, Default)]
pub struct CrFilter {
    /// `None`: every state. `Some(Open)` includes drafts.
    pub state: Option<CrState>,
    pub author_id: Option<String>,
    /// Words in the title.
    pub q: Option<String>,
    /// `new` (default), `old` or `updated`.
    pub sort: Option<String>,
    pub offset: u64,
    pub limit: u64,
}

/// Counts per state, for the list's tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrTotals {
    pub open: u64,
    pub merged: u64,
    pub closed: u64,
}

/// A change to a request's fields (`None`: unchanged).
#[derive(Debug, Clone, Default)]
pub struct CrEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub draft: Option<bool>,
    /// A new base: `(base_ref, base_sha, merge_base_sha)`.
    pub base: Option<(String, String, String)>,
}

impl Store {
    /// Opens a request, with its first revision, its "opened" timeline entry and `events`, in
    /// one transaction. `Err(ChangeRequestExists(n))` if #n is already open from the same head
    /// to the same base.
    pub async fn open_change_request(
        &self,
        new: NewChangeRequest<'_>,
        events: impl Fn(i64) -> Vec<NewEvent>,
    ) -> Result<ChangeRequest, Error> {
        // Numbers are per repository: the next one, drawn again if another request took it
        // between the read and the insert.
        for _ in 0..8 {
            if let Some(n) = self
                .open_pair_number(new.repo_id, new.head_ref, new.base_ref)
                .await?
            {
                return Err(Error::ChangeRequestExists(n));
            }
            let txn = self.begin_write().await?;
            self.lock_outbox(&txn).await?;
            let number: i64 = change_requests::Entity::find()
                .select_only()
                .column_as(change_requests::Column::Number.max(), "max")
                .filter(change_requests::Column::RepoId.eq(new.repo_id))
                .into_tuple::<Option<i64>>()
                .one(&txn)
                .await?
                .flatten()
                .unwrap_or(0)
                + 1;
            let now = Utc::now();
            let id = new_id();
            let inserted = change_requests::ActiveModel {
                id: Set(id.clone()),
                repo_id: Set(new.repo_id.to_owned()),
                number: Set(number),
                title: Set(new.title.to_owned()),
                body: Set(new.body.to_owned()),
                author_id: Set(Some(new.author_id.to_owned())),
                base_ref: Set(new.base_ref.to_owned()),
                head_ref: Set(new.head_ref.to_owned()),
                state: Set(if new.draft {
                    CrState::Draft
                } else {
                    CrState::Open
                }
                .as_str()
                .to_owned()),
                base_sha: Set(new.base_sha.to_owned()),
                head_sha: Set(new.head_sha.to_owned()),
                merge_base_sha: Set(new.merge_base_sha.to_owned()),
                head_deleted: Set(false),
                created_at: Set(now),
                updated_at: Set(now),
                closed_at: Set(None),
                merged_at: Set(None),
                merged_by_id: Set(None),
                merge_sha: Set(None),
                mergeable: Set("unknown".into()),
                conflicts: Set("[]".into()),
                mergeable_head: Set(None),
                mergeable_base: Set(None),
                mergeable_at: Set(None),
                merged_change_base: Set(None),
                merged_change_tip: Set(None),
                imported_from: Set(None),
                imported_author: Set(None),
                auto_merge_method: Set(None),
                auto_merge_delete_branch: Set(false),
                auto_merge_title: Set(None),
                auto_merge_message: Set(None),
                auto_merge_by_id: Set(None),
                auto_merge_at: Set(None),
            }
            .insert(&txn)
            .await;
            let model = match inserted {
                Ok(m) => m,
                Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                    // Another request took the number, or the same pair was just opened: look
                    // again.
                    txn.rollback().await?;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            insert_revision(
                &txn,
                &id,
                1,
                &NewRevision {
                    head_sha: new.head_sha,
                    base_sha: new.base_sha,
                    merge_base_sha: new.merge_base_sha,
                    pusher_id: Some(new.author_id),
                    forced: false,
                    source: "opened",
                },
                now,
            )
            .await?;
            insert_cr_event(
                &txn,
                &id,
                "opened",
                Some(new.author_id),
                serde_json::json!({ "head": new.head_ref, "base": new.base_ref, "draft": new.draft }),
                now,
            )
            .await?;
            Self::insert_events(&txn, events(number)).await?;
            txn.commit().await?;
            return Ok(cr(model));
        }
        Err(Error::Db(sea_orm::DbErr::Custom(
            "could not number the change request: too many at once".into(),
        )))
    }

    /// The number of the open (or draft) request from `head` to `base`, if there is one.
    pub async fn open_pair_number(
        &self,
        repo_id: &str,
        head_ref: &str,
        base_ref: &str,
    ) -> Result<Option<i64>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::RepoId.eq(repo_id))
            .filter(change_requests::Column::HeadRef.eq(head_ref))
            .filter(change_requests::Column::BaseRef.eq(base_ref))
            .filter(change_requests::Column::State.is_in(["open", "draft"]))
            .one(&self.db)
            .await?
            .map(|m| m.number))
    }

    pub async fn change_request(
        &self,
        repo_id: &str,
        number: i64,
    ) -> Result<Option<ChangeRequest>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::RepoId.eq(repo_id))
            .filter(change_requests::Column::Number.eq(number))
            .one(&self.db)
            .await?
            .map(cr))
    }

    /// Requests in a repository, and the counts per state (of everything the other filters
    /// match, whatever the state filter).
    pub async fn change_requests(
        &self,
        repo_id: &str,
        f: &CrFilter,
    ) -> Result<(Vec<ChangeRequest>, CrTotals, bool), Error> {
        let mut base = Condition::all().add(change_requests::Column::RepoId.eq(repo_id));
        if let Some(a) = &f.author_id {
            base = base.add(change_requests::Column::AuthorId.eq(a.clone()));
        }
        if let Some(q) = f.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            for word in q.split_whitespace().take(8) {
                let escaped = word
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_");
                base = base.add(
                    Expr::expr(Func::lower(Expr::col(change_requests::Column::Title))).like(
                        sea_orm::sea_query::LikeExpr::new(format!("%{}%", escaped.to_lowercase()))
                            .escape('\\'),
                    ),
                );
            }
        }
        let count = |states: &'static [&'static str]| {
            change_requests::Entity::find()
                .filter(base.clone())
                .filter(change_requests::Column::State.is_in(states.iter().copied()))
                .count(&self.db)
        };
        let totals = CrTotals {
            open: count(&["open", "draft"]).await?,
            merged: count(&["merged"]).await?,
            closed: count(&["closed"]).await?,
        };
        let mut q = change_requests::Entity::find().filter(base);
        q = match f.state {
            Some(CrState::Open) => {
                q.filter(change_requests::Column::State.is_in(["open", "draft"]))
            }
            Some(s) => q.filter(change_requests::Column::State.eq(s.as_str())),
            None => q,
        };
        q = match f.sort.as_deref() {
            Some("old") => q.order_by_asc(change_requests::Column::Number),
            Some("updated") => q
                .order_by_desc(change_requests::Column::UpdatedAt)
                .order_by_desc(change_requests::Column::Number),
            _ => q.order_by_desc(change_requests::Column::Number),
        };
        let limit = f.limit.clamp(1, 100);
        let mut rows: Vec<ChangeRequest> = q
            .offset(f.offset)
            .limit(limit + 1)
            .all(&self.db)
            .await?
            .into_iter()
            .map(cr)
            .collect();
        let more = rows.len() as u64 > limit;
        rows.truncate(limit as usize);
        Ok((rows, totals, more))
    }

    /// Open or draft requests in a repository whose head or base is `branch`.
    pub async fn open_change_requests_on(
        &self,
        repo_id: &str,
        branch: &str,
    ) -> Result<Vec<ChangeRequest>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::RepoId.eq(repo_id))
            .filter(change_requests::Column::State.is_in(["open", "draft"]))
            .filter(
                Condition::any()
                    .add(change_requests::Column::HeadRef.eq(branch))
                    .add(change_requests::Column::BaseRef.eq(branch)),
            )
            .all(&self.db)
            .await?
            .into_iter()
            .map(cr)
            .collect())
    }

    /// Records a new state of the head: the next revision, the request's shas, a timeline
    /// entry and `events`, in one transaction. `None` if this cause already made a revision
    /// (a push handled twice) or the request is no longer open.
    pub async fn add_revision(
        &self,
        cr_id: &str,
        rev: NewRevision<'_>,
        events: Vec<NewEvent>,
    ) -> Result<Option<Revision>, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let Some(current) = change_requests::Entity::find_by_id(cr_id.to_owned())
            .one(&txn)
            .await?
        else {
            return Ok(None);
        };
        if !CrState::parse(&current.state).is_some_and(CrState::is_open) {
            return Ok(None);
        }
        let seen = cr_revisions::Entity::find()
            .filter(cr_revisions::Column::CrId.eq(cr_id))
            .filter(cr_revisions::Column::Source.eq(rev.source))
            .one(&txn)
            .await?;
        if seen.is_some() {
            return Ok(None);
        }
        let last: i32 = cr_revisions::Entity::find()
            .select_only()
            .column_as(cr_revisions::Column::Number.max(), "max")
            .filter(cr_revisions::Column::CrId.eq(cr_id))
            .into_tuple::<Option<i32>>()
            .one(&txn)
            .await?
            .flatten()
            .unwrap_or(0);
        let now = Utc::now();
        let made = insert_revision(&txn, cr_id, last + 1, &rev, now).await;
        let made = match made {
            Ok(m) => m,
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                // Handled concurrently by someone else.
                txn.rollback().await?;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        change_requests::Entity::update_many()
            .col_expr(change_requests::Column::HeadSha, Expr::value(rev.head_sha))
            .col_expr(change_requests::Column::BaseSha, Expr::value(rev.base_sha))
            .col_expr(
                change_requests::Column::MergeBaseSha,
                Expr::value(rev.merge_base_sha),
            )
            .col_expr(change_requests::Column::HeadDeleted, Expr::value(false))
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id))
            .exec(&txn)
            .await?;
        insert_cr_event(
            &txn,
            cr_id,
            "revision",
            rev.pusher_id,
            serde_json::json!({ "revision": made.number, "head": rev.head_sha, "before": current.head_sha, "forced": rev.forced }),
            now,
        )
        .await?;
        Self::insert_events(&txn, events).await?;
        txn.commit().await?;
        Ok(Some(revision(made)))
    }

    /// Records that the base moved (a push to it): the request's base sha and merge base,
    /// without a new revision (the head is what reviewers review).
    pub async fn move_base(
        &self,
        cr_id: &str,
        base_sha: &str,
        merge_base_sha: &str,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let res = change_requests::Entity::update_many()
            .col_expr(change_requests::Column::BaseSha, Expr::value(base_sha))
            .col_expr(
                change_requests::Column::MergeBaseSha,
                Expr::value(merge_base_sha),
            )
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(Utc::now()))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::State.is_in(["open", "draft"]))
            .filter(change_requests::Column::BaseSha.ne(base_sha))
            .exec(&txn)
            .await?;
        if res.rows_affected == 1 {
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// The head branch was deleted (or came back): recorded on the request and its timeline.
    pub async fn set_head_deleted(
        &self,
        cr_id: &str,
        deleted: bool,
        actor_id: Option<&str>,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let res = change_requests::Entity::update_many()
            .col_expr(change_requests::Column::HeadDeleted, Expr::value(deleted))
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::HeadDeleted.eq(!deleted))
            .exec(&txn)
            .await?;
        if res.rows_affected == 1 {
            insert_cr_event(
                &txn,
                cr_id,
                if deleted {
                    "head_deleted"
                } else {
                    "head_restored"
                },
                actor_id,
                serde_json::json!({}),
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// Changes a request's fields, with a timeline entry per change and `events`. Returns the
    /// request as it now is.
    pub async fn edit_change_request(
        &self,
        cr_id: &str,
        actor_id: &str,
        edit: CrEdit,
        events: Vec<NewEvent>,
    ) -> Result<Option<ChangeRequest>, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let Some(current) = change_requests::Entity::find_by_id(cr_id.to_owned())
            .one(&txn)
            .await?
        else {
            return Ok(None);
        };
        let now = Utc::now();
        let mut q = change_requests::Entity::update_many()
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id));
        let mut changed = false;
        let mut needs_open = false;
        // Several entries from one edit keep their order: each a microsecond after the last.
        let mut tick = 0i64;
        let mut at = || {
            tick += 1;
            now + chrono::Duration::microseconds(tick)
        };
        if let Some(t) = edit.title.filter(|t| *t != current.title) {
            insert_cr_event(
                &txn,
                cr_id,
                "retitled",
                Some(actor_id),
                serde_json::json!({ "from": current.title, "to": t }),
                at(),
            )
            .await?;
            q = q.col_expr(change_requests::Column::Title, Expr::value(t));
            changed = true;
        }
        if let Some(b) = edit.body.filter(|b| *b != current.body) {
            insert_cr_event(
                &txn,
                cr_id,
                "edited",
                Some(actor_id),
                serde_json::json!({}),
                at(),
            )
            .await?;
            q = q.col_expr(change_requests::Column::Body, Expr::value(b));
            changed = true;
        }
        let state = CrState::parse(&current.state);
        if let Some(draft) = edit.draft
            && state.is_some_and(CrState::is_open)
            && draft != (state == Some(CrState::Draft))
        {
            insert_cr_event(
                &txn,
                cr_id,
                if draft { "draft" } else { "ready" },
                Some(actor_id),
                serde_json::json!({}),
                at(),
            )
            .await?;
            q = q.col_expr(
                change_requests::Column::State,
                Expr::value(if draft { "draft" } else { "open" }),
            );
            changed = true;
            needs_open = true;
        }
        let new_base = edit
            .base
            .as_ref()
            .map(|(r, _, _)| r.clone())
            .unwrap_or_else(|| current.base_ref.clone());
        if let Some((base_ref, base_sha, merge_base)) =
            edit.base.filter(|(r, _, _)| *r != current.base_ref)
        {
            insert_cr_event(
                &txn,
                cr_id,
                "base_changed",
                Some(actor_id),
                serde_json::json!({ "from": current.base_ref, "to": base_ref }),
                at(),
            )
            .await?;
            q = q
                .col_expr(change_requests::Column::BaseRef, Expr::value(base_ref))
                .col_expr(change_requests::Column::BaseSha, Expr::value(base_sha))
                .col_expr(
                    change_requests::Column::MergeBaseSha,
                    Expr::value(merge_base),
                );
            changed = true;
            needs_open = true;
        }
        if changed {
            // Moving the base or the draft state needs the request still open, checked in the
            // update itself: a close or merge in between wins.
            if needs_open {
                q = q.filter(change_requests::Column::State.is_in(["open", "draft"]));
            }
            match q.exec(&txn).await {
                Ok(r) if needs_open && r.rows_affected == 0 => {
                    txn.rollback().await?;
                    return Err(Error::ChangeRequestNotOpen);
                }
                Ok(_) => {}
                Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                    txn.rollback().await?;
                    let n = self
                        .open_pair_number(&current.repo_id, &current.head_ref, &new_base)
                        .await?;
                    return Err(Error::ChangeRequestExists(n.unwrap_or(0)));
                }
                Err(e) => return Err(e.into()),
            }
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(change_requests::Entity::find_by_id(cr_id.to_owned())
            .one(&self.db)
            .await?
            .map(cr))
    }

    /// Closes or reopens a request. `Ok(false)` if it was not in the state to be moved from.
    /// Reopening fails with `ChangeRequestExists` if the same pair has been opened since.
    pub async fn set_closed(
        &self,
        cr_id: &str,
        close: bool,
        actor_id: &str,
        reason: Option<&str>,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let Some(current) = change_requests::Entity::find_by_id(cr_id.to_owned())
            .one(&txn)
            .await?
        else {
            return Ok(false);
        };
        // A draft closed and reopened comes back a draft: the close remembers.
        let was_draft = current.state == "draft";
        let reopen_as = if close {
            "open"
        } else {
            let last_close = cr_events::Entity::find()
                .filter(cr_events::Column::CrId.eq(cr_id))
                .filter(cr_events::Column::Kind.eq("closed"))
                .order_by_desc(cr_events::Column::CreatedAt)
                .order_by_desc(cr_events::Column::Id)
                .one(&txn)
                .await?;
            let draft = last_close
                .and_then(|e| serde_json::from_str::<serde_json::Value>(&e.data).ok())
                .and_then(|d| d["draft"].as_bool())
                .unwrap_or(false);
            if draft { "draft" } else { "open" }
        };
        let (from, to): (&[&str], &str) = if close {
            (&["open", "draft"], "closed")
        } else {
            (&["closed"], reopen_as)
        };
        let res = change_requests::Entity::update_many()
            .col_expr(change_requests::Column::State, Expr::value(to))
            .col_expr(
                change_requests::Column::ClosedAt,
                Expr::value(if close { Some(now) } else { None }),
            )
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::State.is_in(from.iter().copied()))
            .exec(&txn)
            .await;
        let res = match res {
            Ok(r) => r,
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                txn.rollback().await?;
                let current = change_requests::Entity::find_by_id(cr_id.to_owned())
                    .one(&self.db)
                    .await?
                    .ok_or(Error::PendingGone)?;
                let n = self
                    .open_pair_number(&current.repo_id, &current.head_ref, &current.base_ref)
                    .await?;
                return Err(Error::ChangeRequestExists(n.unwrap_or(0)));
            }
            Err(e) => return Err(e.into()),
        };
        if res.rows_affected == 1 && close && current.auto_merge_method.is_some() {
            // Closed: it will not merge itself.
            change_requests::Entity::update_many()
                .col_expr(
                    change_requests::Column::AutoMergeMethod,
                    Expr::value(Option::<String>::None),
                )
                .filter(change_requests::Column::Id.eq(cr_id))
                .exec(&txn)
                .await?;
            insert_cr_event(
                &txn,
                cr_id,
                "auto_merge_disabled",
                Some(actor_id),
                serde_json::json!({ "reason": "closed" }),
                now,
            )
            .await?;
        }
        if res.rows_affected == 1 {
            insert_cr_event(
                &txn,
                cr_id,
                if close { "closed" } else { "reopened" },
                Some(actor_id),
                if close {
                    serde_json::json!({ "reason": reason, "draft": was_draft })
                } else {
                    serde_json::json!({})
                },
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// Marks an open request merged (its head reached its base, by a push or a merge).
    /// Marks a request merged: the base is at `merge_sha`, and what the merge brought in is the
    /// diff `change` (from, to), when it is known.
    pub async fn mark_merged(
        &self,
        cr_id: &str,
        change: Option<(&str, &str)>,
        merge_sha: &str,
        merged_by: Option<&str>,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        self.mark_merged_from(
            cr_id,
            change,
            merge_sha,
            merged_by,
            events,
            &["open", "draft"],
        )
        .await
    }

    /// Records a merge the server has already made: the base holds it, so the request is
    /// merged even if it was closed in the meantime. If a push's sync got there first with the
    /// same result, what the merge brought in is corrected to what the server knows exactly.
    pub async fn record_server_merge(
        &self,
        cr_id: &str,
        change: (&str, &str),
        merge_sha: &str,
        merged_by: Option<&str>,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        if self
            .mark_merged_from(
                cr_id,
                Some(change),
                merge_sha,
                merged_by,
                events,
                &["open", "draft", "closed"],
            )
            .await?
        {
            return Ok(true);
        }
        change_requests::Entity::update_many()
            .col_expr(
                change_requests::Column::MergedChangeBase,
                Expr::value(change.0),
            )
            .col_expr(
                change_requests::Column::MergedChangeTip,
                Expr::value(change.1),
            )
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::State.eq("merged"))
            .filter(change_requests::Column::MergeSha.eq(merge_sha))
            .exec(&self.db)
            .await?;
        Ok(false)
    }

    async fn mark_merged_from(
        &self,
        cr_id: &str,
        change: Option<(&str, &str)>,
        merge_sha: &str,
        merged_by: Option<&str>,
        events: Vec<NewEvent>,
        states: &[&str],
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let res = change_requests::Entity::update_many()
            .col_expr(change_requests::Column::State, Expr::value("merged"))
            .col_expr(change_requests::Column::MergedAt, Expr::value(now))
            .col_expr(change_requests::Column::MergedById, Expr::value(merged_by))
            .col_expr(change_requests::Column::MergeSha, Expr::value(merge_sha))
            .col_expr(
                change_requests::Column::MergedChangeBase,
                Expr::value(change.map(|c| c.0)),
            )
            .col_expr(
                change_requests::Column::MergedChangeTip,
                Expr::value(change.map(|c| c.1)),
            )
            // Merged: nothing left to arm.
            .col_expr(
                change_requests::Column::AutoMergeMethod,
                Expr::value(Option::<String>::None),
            )
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::State.is_in(states.iter().copied()))
            .exec(&txn)
            .await?;
        if res.rows_affected == 1 {
            insert_cr_event(
                &txn,
                cr_id,
                "merged",
                merged_by,
                serde_json::json!({ "sha": merge_sha }),
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// Arms an open or draft request to merge itself, replacing how it was armed before.
    /// `Ok(false)` if it is not open.
    pub async fn arm_auto_merge(
        &self,
        cr_id: &str,
        arm: &AutoMerge,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        // Stored as every backend keeps it (microseconds), so a disarm can match it exactly.
        let at = chrono::DurationRound::duration_trunc(arm.at, chrono::TimeDelta::microseconds(1))
            .unwrap_or(arm.at);
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let res = change_requests::Entity::update_many()
            .col_expr(
                change_requests::Column::AutoMergeMethod,
                Expr::value(arm.method.as_str()),
            )
            .col_expr(
                change_requests::Column::AutoMergeDeleteBranch,
                Expr::value(arm.delete_branch),
            )
            .col_expr(
                change_requests::Column::AutoMergeTitle,
                Expr::value(arm.commit_title.clone()),
            )
            .col_expr(
                change_requests::Column::AutoMergeMessage,
                Expr::value(arm.commit_message.clone()),
            )
            .col_expr(
                change_requests::Column::AutoMergeById,
                Expr::value(arm.by_id.as_str()),
            )
            .col_expr(change_requests::Column::AutoMergeAt, Expr::value(at))
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(at))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::State.is_in(["open", "draft"]))
            .exec(&txn)
            .await?;
        if res.rows_affected == 1 {
            insert_cr_event(
                &txn,
                cr_id,
                "auto_merge_enabled",
                Some(&arm.by_id),
                serde_json::json!({ "method": arm.method, "delete_branch": arm.delete_branch }),
                at,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// Disarms a request, by `actor_id` (or by the server, `None`) for `reason`, if it was
    /// armed by `armed_by` (any arming when `None`): a disarm for an arming since replaced
    /// does nothing. `Ok(false)` if there was nothing to disarm.
    pub async fn disarm_auto_merge(
        &self,
        cr_id: &str,
        armed_by: Option<(&str, DateTime<Utc>)>,
        actor_id: Option<&str>,
        reason: &str,
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let now = Utc::now();
        let mut q = change_requests::Entity::update_many()
            .col_expr(
                change_requests::Column::AutoMergeMethod,
                Expr::value(Option::<String>::None),
            )
            .col_expr(change_requests::Column::UpdatedAt, Expr::value(now))
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::AutoMergeMethod.is_not_null());
        if let Some((by, at)) = armed_by {
            q = q
                .filter(change_requests::Column::AutoMergeById.eq(by))
                .filter(change_requests::Column::AutoMergeAt.eq(at));
        }
        let res = q.exec(&txn).await?;
        if res.rows_affected == 1 {
            insert_cr_event(
                &txn,
                cr_id,
                "auto_merge_disabled",
                actor_id,
                serde_json::json!({ "reason": reason }),
                now,
            )
            .await?;
            Self::insert_events(&txn, events).await?;
        }
        txn.commit().await?;
        Ok(res.rows_affected == 1)
    }

    /// Open requests armed to merge themselves, as `(repo_id, number)`: what a restarted
    /// server looks at again.
    pub async fn armed_change_requests(&self) -> Result<Vec<(String, i64)>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::AutoMergeMethod.is_not_null())
            .filter(change_requests::Column::State.is_in(["open", "draft"]))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| (m.repo_id, m.number))
            .collect())
    }

    /// Adds an entry to a request's timeline, with `events`.
    pub async fn note_cr_event(
        &self,
        cr_id: &str,
        kind: &str,
        actor_id: Option<&str>,
        data: serde_json::Value,
        events: Vec<NewEvent>,
    ) -> Result<(), Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        insert_cr_event(&txn, cr_id, kind, actor_id, data, Utc::now()).await?;
        Self::insert_events(&txn, events).await?;
        txn.commit().await?;
        Ok(())
    }

    /// Records whether a request merges cleanly, if its head and base are still the ones it was
    /// worked out for (a push since then wins), with `events`. Whether it was recorded and
    /// changed anything.
    pub async fn set_mergeability(
        &self,
        cr_id: &str,
        head_sha: &str,
        base_sha: &str,
        state: &str,
        conflicts: &[String],
        events: Vec<NewEvent>,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        let Some(current) = change_requests::Entity::find_by_id(cr_id.to_owned())
            .one(&txn)
            .await?
        else {
            return Ok(false);
        };
        if current.head_sha != head_sha || current.base_sha != base_sha {
            return Ok(false);
        }
        let conflicts_json = serde_json::to_string(conflicts).unwrap_or_else(|_| "[]".into());
        let unchanged = current.mergeable == state
            && current.conflicts == conflicts_json
            && current.mergeable_head.as_deref() == Some(head_sha)
            && current.mergeable_base.as_deref() == Some(base_sha);
        if unchanged {
            return Ok(false);
        }
        change_requests::Entity::update_many()
            .col_expr(change_requests::Column::Mergeable, Expr::value(state))
            .col_expr(
                change_requests::Column::Conflicts,
                Expr::value(conflicts_json),
            )
            .col_expr(
                change_requests::Column::MergeableHead,
                Expr::value(head_sha),
            )
            .col_expr(
                change_requests::Column::MergeableBase,
                Expr::value(base_sha),
            )
            .col_expr(
                change_requests::Column::MergeableAt,
                Expr::value(Utc::now()),
            )
            .filter(change_requests::Column::Id.eq(cr_id))
            .filter(change_requests::Column::HeadSha.eq(head_sha))
            .filter(change_requests::Column::BaseSha.eq(base_sha))
            .exec(&txn)
            .await?;
        Self::insert_events(&txn, events).await?;
        txn.commit().await?;
        Ok(true)
    }

    /// A request's revisions, oldest first.
    pub async fn cr_revisions(&self, cr_id: &str) -> Result<Vec<Revision>, Error> {
        Ok(cr_revisions::Entity::find()
            .filter(cr_revisions::Column::CrId.eq(cr_id))
            .order_by_asc(cr_revisions::Column::Number)
            .all(&self.db)
            .await?
            .into_iter()
            .map(revision)
            .collect())
    }

    /// A request's timeline, oldest first.
    pub async fn cr_timeline(&self, cr_id: &str) -> Result<Vec<CrEvent>, Error> {
        Ok(cr_events::Entity::find()
            .filter(cr_events::Column::CrId.eq(cr_id))
            .order_by_asc(cr_events::Column::CreatedAt)
            .order_by_asc(cr_events::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| CrEvent {
                id: m.id,
                kind: m.kind,
                actor_id: m.actor_id,
                data: m.data,
                created_at: m.created_at,
            })
            .collect())
    }
}

async fn insert_revision(
    txn: &DatabaseTransaction,
    cr_id: &str,
    number: i32,
    rev: &NewRevision<'_>,
    now: DateTime<Utc>,
) -> Result<cr_revisions::Model, sea_orm::DbErr> {
    cr_revisions::ActiveModel {
        id: Set(new_id()),
        cr_id: Set(cr_id.to_owned()),
        number: Set(number),
        head_sha: Set(rev.head_sha.to_owned()),
        base_sha: Set(rev.base_sha.to_owned()),
        merge_base_sha: Set(rev.merge_base_sha.to_owned()),
        pusher_id: Set(rev.pusher_id.map(str::to_owned)),
        forced: Set(rev.forced),
        source: Set(rev.source.to_owned()),
        created_at: Set(now),
    }
    .insert(txn)
    .await
}

async fn insert_cr_event(
    txn: &DatabaseTransaction,
    cr_id: &str,
    kind: &str,
    actor_id: Option<&str>,
    data: serde_json::Value,
    now: DateTime<Utc>,
) -> Result<(), sea_orm::DbErr> {
    cr_events::ActiveModel {
        id: Set(new_id()),
        cr_id: Set(cr_id.to_owned()),
        kind: Set(kind.to_owned()),
        actor_id: Set(actor_id.map(str::to_owned)),
        data: Set(data.to_string()),
        created_at: Set(now),
    }
    .insert(txn)
    .await?;
    Ok(())
}
