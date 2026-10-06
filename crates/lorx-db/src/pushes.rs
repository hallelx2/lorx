//! Branch rules, the ref history of pushes, and the event outbox (HAL-1491, HAL-1434).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use lorx_core::{BranchRule, ReviewLevel};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, SqlErr,
    sea_query::{Expr, OnConflict},
};

use crate::{
    Backend, Error, Store,
    entity::{branch_rules, event_consumers, events, ref_updates},
    new_id,
};

/// Where a ref update stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefUpdateStatus {
    /// Accepted by the pre-receive hook; git has not yet said whether it moved the ref.
    Pending,
    /// git moved the ref.
    Applied,
    /// git did not move the ref (another push won the race, the push was atomic and something
    /// else failed, the connection dropped).
    Failed,
}

impl RefUpdateStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Failed => "failed",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "applied" => Self::Applied,
            "failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

/// One ref a push changed, or tried to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefUpdate {
    pub id: String,
    /// Every update of one `git push` shares this.
    pub push_id: String,
    pub repo_id: String,
    pub ref_name: String,
    pub before: String,
    pub after: String,
    pub forced: bool,
    pub pusher_id: Option<String>,
    pub token_id: Option<String>,
    pub status: RefUpdateStatus,
    /// Whether the old head is kept at `refs/lorx/history/<id>`.
    pub history_kept: bool,
    pub created_at: DateTime<Utc>,
    pub settled_at: Option<DateTime<Utc>>,
}

fn ref_update(m: ref_updates::Model) -> RefUpdate {
    RefUpdate {
        id: m.id,
        push_id: m.push_id,
        repo_id: m.repo_id,
        ref_name: m.ref_name,
        before: m.before_oid,
        after: m.after_oid,
        forced: m.forced,
        pusher_id: m.pusher_id,
        token_id: m.token_id,
        status: RefUpdateStatus::parse(&m.status),
        history_kept: m.history_kept,
        created_at: m.created_at,
        settled_at: m.settled_at,
    }
}

/// A ref update the pre-receive hook accepted.
pub struct NewRefUpdate<'a> {
    pub ref_name: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    pub forced: bool,
}

/// What became of one pending update.
pub struct Settlement {
    pub id: String,
    pub applied: bool,
    pub history_kept: bool,
}

/// An event to append to the outbox.
pub struct NewEvent {
    pub kind: String,
    pub repo_id: Option<String>,
    /// JSON.
    pub payload: String,
}

/// An event as stored: `seq` orders the outbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub seq: i64,
    pub id: String,
    pub kind: String,
    pub repo_id: Option<String>,
    pub payload: String,
    pub created_at: DateTime<Utc>,
}

fn branch_rule(m: branch_rules::Model) -> BranchRule {
    BranchRule {
        id: m.id,
        repo_id: m.repo_id,
        pattern: m.pattern,
        block_force_push: m.block_force_push,
        block_deletion: m.block_deletion,
        require_change_request: m.require_change_request,
        require_checks: m.require_checks,
        // An unknown level (written by a newer server) doesn't block rather than failing every read.
        review_block_at: m.review_block_at.as_deref().and_then(ReviewLevel::parse),
        created_at: m.created_at,
        updated_at: m.updated_at,
    }
}

/// The rule settings a caller can set.
#[derive(Debug, Clone, Copy, Default)]
pub struct BranchRuleFlags {
    pub block_force_push: bool,
    pub block_deletion: bool,
    pub require_change_request: bool,
    pub require_checks: bool,
    pub review_block_at: Option<ReviewLevel>,
}

/// Any constant: the lock that makes events commit in `seq` order on Postgres.
const EVENTS_LOCK: i64 = 0x6c6f_7278_6576; // "lorxev"

impl Store {
    /// Holds the outbox lock until the transaction ends. On Postgres, sequence values are
    /// handed out before commit, so two transactions could commit seq 11 before seq 10, and a
    /// consumer that had read up to 11 would never see 10. Serialising the writers closes that.
    /// SQLite has one writer at a time already.
    pub(crate) async fn lock_outbox(&self, txn: &DatabaseTransaction) -> Result<(), Error> {
        match self.backend() {
            Backend::Postgres => {
                txn.execute_unprepared(&format!("SELECT pg_advisory_xact_lock({EVENTS_LOCK})"))
                    .await?;
            }
            // SQLite has one writer at a time, and `begin_write` made this transaction the
            // writer with its first statement.
            Backend::Sqlite => {}
        }
        Ok(())
    }

    pub(crate) async fn insert_events(
        txn: &DatabaseTransaction,
        list: Vec<NewEvent>,
    ) -> Result<(), Error> {
        let now = Utc::now();
        // Inserted in order, one at a time: `seq` is assigned per row, and a multi-row insert
        // does not promise to assign it in list order on every backend.
        for e in list {
            events::ActiveModel {
                id: Set(new_id()),
                kind: Set(e.kind),
                repo_id: Set(e.repo_id),
                payload: Set(e.payload),
                created_at: Set(now),
                ..Default::default()
            }
            .insert(txn)
            .await?;
        }
        Ok(())
    }

    // ---- branch rules ---------------------------------------------------------------------

    /// A repository's branch rules, in pattern order.
    pub async fn branch_rules(&self, repo_id: &str) -> Result<Vec<BranchRule>, Error> {
        Ok(branch_rules::Entity::find()
            .filter(branch_rules::Column::RepoId.eq(repo_id))
            .order_by_asc(branch_rules::Column::Pattern)
            .all(&self.db)
            .await?
            .into_iter()
            .map(branch_rule)
            .collect())
    }

    /// Adds a rule. Fails with [`Error::BranchRuleExists`] when `pattern` already has one.
    pub async fn create_branch_rule(
        &self,
        repo_id: &str,
        pattern: &str,
        flags: BranchRuleFlags,
    ) -> Result<BranchRule, Error> {
        let now = Utc::now();
        let m = branch_rules::ActiveModel {
            id: Set(new_id()),
            repo_id: Set(repo_id.to_owned()),
            pattern: Set(pattern.to_owned()),
            block_force_push: Set(flags.block_force_push),
            block_deletion: Set(flags.block_deletion),
            require_change_request: Set(flags.require_change_request),
            require_checks: Set(flags.require_checks),
            review_block_at: Set(flags.review_block_at.map(|l| l.as_str().to_owned())),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await
        .map_err(|e| match e.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => Error::BranchRuleExists,
            _ => e.into(),
        })?;
        Ok(branch_rule(m))
    }

    /// Changes the rule `id` of `repo_id`. None if there is no such rule (any more).
    pub async fn update_branch_rule(
        &self,
        repo_id: &str,
        id: &str,
        flags: BranchRuleFlags,
    ) -> Result<Option<BranchRule>, Error> {
        let res = branch_rules::Entity::update_many()
            .col_expr(
                branch_rules::Column::BlockForcePush,
                Expr::value(flags.block_force_push),
            )
            .col_expr(
                branch_rules::Column::BlockDeletion,
                Expr::value(flags.block_deletion),
            )
            .col_expr(
                branch_rules::Column::RequireChangeRequest,
                Expr::value(flags.require_change_request),
            )
            .col_expr(
                branch_rules::Column::RequireChecks,
                Expr::value(flags.require_checks),
            )
            .col_expr(
                branch_rules::Column::ReviewBlockAt,
                Expr::value(flags.review_block_at.map(|l| l.as_str().to_owned())),
            )
            .col_expr(branch_rules::Column::UpdatedAt, Expr::value(Utc::now()))
            .filter(branch_rules::Column::Id.eq(id))
            .filter(branch_rules::Column::RepoId.eq(repo_id))
            .exec(&self.db)
            .await?;
        if res.rows_affected == 0 {
            return Ok(None);
        }
        Ok(branch_rules::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(branch_rule))
    }

    /// Removes the rule for `pattern`. False if there was none.
    pub async fn delete_branch_rule(&self, repo_id: &str, pattern: &str) -> Result<bool, Error> {
        let res = branch_rules::Entity::delete_many()
            .filter(branch_rules::Column::RepoId.eq(repo_id))
            .filter(branch_rules::Column::Pattern.eq(pattern))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected > 0)
    }

    // ---- ref history -----------------------------------------------------------------------

    /// Records the updates of one push the pre-receive hook accepted, as pending.
    pub async fn record_pending_push(
        &self,
        push_id: &str,
        repo_id: &str,
        pusher_id: Option<&str>,
        token_id: Option<&str>,
        updates: &[NewRefUpdate<'_>],
    ) -> Result<Vec<RefUpdate>, Error> {
        let now = Utc::now();
        let models: Vec<ref_updates::Model> = updates
            .iter()
            .map(|u| ref_updates::Model {
                id: new_id(),
                push_id: push_id.to_owned(),
                repo_id: repo_id.to_owned(),
                ref_name: u.ref_name.to_owned(),
                before_oid: u.before.to_owned(),
                after_oid: u.after.to_owned(),
                forced: u.forced,
                pusher_id: pusher_id.map(str::to_owned),
                token_id: token_id.map(str::to_owned),
                status: RefUpdateStatus::Pending.as_str().to_owned(),
                history_kept: false,
                created_at: now,
                settled_at: None,
            })
            .collect();
        // One statement per chunk (a push may carry up to `git.max_ref_updates` refs; SQLite
        // allows at most 32766 bound values per statement, 13 per row here).
        let txn = self.begin_write().await?;
        for chunk in models.chunks(500) {
            ref_updates::Entity::insert_many(
                chunk.iter().cloned().map(ref_updates::ActiveModel::from),
            )
            .exec(&txn)
            .await?;
        }
        txn.commit().await?;
        Ok(models.into_iter().map(ref_update).collect())
    }

    /// Pending updates: of one push, or all of them created before `before`.
    pub async fn pending_ref_updates(
        &self,
        push_id: Option<&str>,
        before: Option<DateTime<Utc>>,
    ) -> Result<Vec<RefUpdate>, Error> {
        let mut q = ref_updates::Entity::find()
            .filter(ref_updates::Column::Status.eq(RefUpdateStatus::Pending.as_str()));
        if let Some(p) = push_id {
            q = q.filter(ref_updates::Column::PushId.eq(p));
        }
        if let Some(b) = before {
            q = q.filter(ref_updates::Column::CreatedAt.lt(b));
        }
        Ok(q.order_by_asc(ref_updates::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(ref_update)
            .collect())
    }

    /// Settles pending updates, and appends the events of those applied, in one transaction.
    /// An update already settled (post-receive and the reconciler both reporting) is left
    /// alone and produces no second event. `event_for` builds the event of an applied update.
    /// Returns the updates this call applied.
    pub async fn settle_ref_updates(
        &self,
        settlements: &[Settlement],
        event_for: impl Fn(&RefUpdate) -> NewEvent,
    ) -> Result<Vec<RefUpdate>, Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        // The rows still pending, locked on Postgres so a concurrent settle of the same rows
        // (post-receive and the reconciler both reporting) waits here and then finds them
        // settled. SQLite has one writer at a time already.
        let mut still_pending: HashMap<String, ref_updates::Model> = HashMap::new();
        for chunk in settlements.chunks(500) {
            let ids: Vec<String> = chunk.iter().map(|s| s.id.clone()).collect();
            let mut q = ref_updates::Entity::find()
                .filter(ref_updates::Column::Id.is_in(ids))
                .filter(ref_updates::Column::Status.eq(RefUpdateStatus::Pending.as_str()));
            if self.backend() == Backend::Postgres {
                q = q.lock_exclusive();
            }
            for m in q.all(&txn).await? {
                still_pending.insert(m.id.clone(), m);
            }
        }
        let mine: Vec<&Settlement> = settlements
            .iter()
            .filter(|s| still_pending.contains_key(&s.id))
            .collect();
        let ids_where = |pick: &dyn Fn(&Settlement) -> bool| -> Vec<String> {
            mine.iter()
                .filter(|s| pick(s))
                .map(|s| s.id.clone())
                .collect()
        };
        for (status, ids) in [
            (RefUpdateStatus::Applied, ids_where(&|s| s.applied)),
            (RefUpdateStatus::Failed, ids_where(&|s| !s.applied)),
        ] {
            for chunk in ids.chunks(500) {
                ref_updates::Entity::update_many()
                    .col_expr(ref_updates::Column::Status, Expr::value(status.as_str()))
                    .col_expr(ref_updates::Column::SettledAt, Expr::value(now))
                    .filter(ref_updates::Column::Id.is_in(chunk.to_vec()))
                    .exec(&txn)
                    .await?;
            }
        }
        for chunk in ids_where(&|s| s.history_kept).chunks(500) {
            ref_updates::Entity::update_many()
                .col_expr(ref_updates::Column::HistoryKept, Expr::value(true))
                .filter(ref_updates::Column::Id.is_in(chunk.to_vec()))
                .exec(&txn)
                .await?;
        }
        // Events in the order the updates were made.
        let mut applied: Vec<RefUpdate> = mine
            .iter()
            .filter(|s| s.applied)
            .filter_map(|s| {
                let mut m = still_pending.remove(&s.id)?;
                m.status = RefUpdateStatus::Applied.as_str().to_owned();
                m.history_kept = s.history_kept;
                m.settled_at = Some(now);
                Some(ref_update(m))
            })
            .collect();
        applied.sort_by(|a, b| a.id.cmp(&b.id));
        let new_events = applied.iter().map(&event_for).collect();
        // The outbox lock last and briefly: it serialises every event writer.
        self.lock_outbox(&txn).await?;
        Self::insert_events(&txn, new_events).await?;
        txn.commit().await?;
        Ok(applied)
    }

    /// A repository's ref updates (of one ref, if `ref_name` is given), newest first, `limit`
    /// at a time after the `cursor` id.
    pub async fn ref_updates_of_repo(
        &self,
        repo_id: &str,
        ref_name: Option<&str>,
        cursor: Option<&str>,
        limit: u64,
    ) -> Result<Vec<RefUpdate>, Error> {
        let mut q = ref_updates::Entity::find().filter(ref_updates::Column::RepoId.eq(repo_id));
        if let Some(r) = ref_name {
            q = q.filter(ref_updates::Column::RefName.eq(r));
        }
        if let Some(c) = cursor {
            q = q.filter(ref_updates::Column::Id.lt(c));
        }
        Ok(q.order_by_desc(ref_updates::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(ref_update)
            .collect())
    }

    // ---- events ----------------------------------------------------------------------------

    /// Appends events on their own (events that come with no other change).
    pub async fn append_events(&self, list: Vec<NewEvent>) -> Result<(), Error> {
        let txn = self.begin_write().await?;
        self.lock_outbox(&txn).await?;
        Self::insert_events(&txn, list).await?;
        txn.commit().await?;
        Ok(())
    }

    /// The newest event's `seq` (0 when there is none).
    pub async fn latest_event_seq(&self) -> Result<i64, Error> {
        Ok(events::Entity::find()
            .select_only()
            .column_as(events::Column::Seq.max(), "max")
            .into_tuple::<Option<i64>>()
            .one(&self.db)
            .await?
            .flatten()
            .unwrap_or(0))
    }

    /// Up to `limit` events of these repositories after `after_seq`, in order.
    pub async fn repo_events_after(
        &self,
        after_seq: i64,
        repo_ids: &[String],
        limit: u64,
    ) -> Result<Vec<StoredEvent>, Error> {
        if repo_ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(events::Entity::find()
            .filter(events::Column::Seq.gt(after_seq))
            .filter(events::Column::RepoId.is_in(repo_ids.iter().cloned()))
            .order_by_asc(events::Column::Seq)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| StoredEvent {
                seq: m.seq,
                id: m.id,
                kind: m.kind,
                repo_id: m.repo_id,
                payload: m.payload,
                created_at: m.created_at,
            })
            .collect())
    }

    /// Up to `limit` events after `after_seq`, in order.
    pub async fn events_after(
        &self,
        after_seq: i64,
        limit: u64,
    ) -> Result<Vec<StoredEvent>, Error> {
        Ok(events::Entity::find()
            .filter(events::Column::Seq.gt(after_seq))
            .order_by_asc(events::Column::Seq)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| StoredEvent {
                seq: m.seq,
                id: m.id,
                kind: m.kind,
                repo_id: m.repo_id,
                payload: m.payload,
                created_at: m.created_at,
            })
            .collect())
    }

    /// How far `consumer` has read (0: nothing yet).
    pub async fn event_cursor(&self, consumer: &str) -> Result<i64, Error> {
        Ok(event_consumers::Entity::find_by_id(consumer.to_owned())
            .one(&self.db)
            .await?
            .map(|m| m.last_seq)
            .unwrap_or(0))
    }

    /// Records that `consumer` has handled everything up to `seq`. Never moves backwards, even
    /// when two acknowledgements race: one statement, keeping the larger value.
    pub async fn advance_event_cursor(&self, consumer: &str, seq: i64) -> Result<(), Error> {
        event_consumers::Entity::insert(event_consumers::ActiveModel {
            name: Set(consumer.to_owned()),
            last_seq: Set(seq),
            updated_at: Set(Utc::now()),
        })
        .on_conflict(
            OnConflict::column(event_consumers::Column::Name)
                .value(
                    event_consumers::Column::LastSeq,
                    Expr::cust(
                        "CASE WHEN excluded.last_seq > event_consumers.last_seq \
                         THEN excluded.last_seq ELSE event_consumers.last_seq END",
                    ),
                )
                .value(
                    event_consumers::Column::UpdatedAt,
                    Expr::cust("excluded.updated_at"),
                )
                .to_owned(),
        )
        .exec(&self.db)
        .await?;
        Ok(())
    }
}
