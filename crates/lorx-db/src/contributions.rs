//! The commit index behind contribution calendars and activity (HAL-1597): every commit on each
//! repository's default branch, with its author's email and date, and how far each repository
//! has been read. Commits are attributed to accounts when read, by verified email.

use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set,
    TransactionTrait, sea_query::OnConflict,
};

use crate::{
    Error, Store,
    entity::{change_requests, commit_index, cr_reviews, emails, repo_scans, repos},
};

/// One commit on a default branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedCommit {
    pub sha: String,
    pub author_name: String,
    /// The author's email, lower-cased (as account emails are keyed).
    pub author_email_key: String,
    pub authored_at: DateTime<Utc>,
    /// The author's own calendar day, `YYYY-MM-DD`, in the commit's timezone.
    pub authored_day: String,
    /// The first line of the message.
    pub summary: String,
}

/// How far a repository's default branch has been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoScan {
    pub branch: String,
    pub head: String,
    pub commits: i64,
    pub scanned_at: DateTime<Utc>,
}

/// A commit an account wrote, found by one of its emails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoredCommit {
    pub repo_id: String,
    pub sha: String,
    pub authored_at: DateTime<Utc>,
    pub authored_day: String,
    pub summary: String,
}

/// A change request an account opened, or merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrActivity {
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub state: String,
    pub at: DateTime<Utc>,
}

/// A review an account gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewActivity {
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub verdict: String,
    pub at: DateTime<Utc>,
}

/// Rows written per statement: far below both backends' parameter limits.
const CHUNK: usize = 200;

impl Store {
    pub async fn repo_scan(&self, repo_id: &str) -> Result<Option<RepoScan>, Error> {
        Ok(repo_scans::Entity::find_by_id(repo_id.to_owned())
            .one(&self.db)
            .await?
            .map(|m| RepoScan {
                branch: m.branch,
                head: m.head,
                commits: m.commits,
                scanned_at: m.scanned_at,
            }))
    }

    /// Records `commits` for `repo_id` and that its `branch` has been read up to `head`, in one
    /// transaction. With `replace`, the repository's index is first emptied (a force push, or a
    /// new default branch, can drop commits). Commits already indexed are left as they are.
    pub async fn index_commits(
        &self,
        repo_id: &str,
        branch: &str,
        head: &str,
        commits: &[IndexedCommit],
        replace: bool,
    ) -> Result<(), Error> {
        let txn = self.db.begin().await?;
        if replace {
            commit_index::Entity::delete_many()
                .filter(commit_index::Column::RepoId.eq(repo_id))
                .exec(&txn)
                .await?;
        }
        for chunk in commits.chunks(CHUNK) {
            let rows = chunk.iter().map(|c| commit_index::ActiveModel {
                repo_id: Set(repo_id.to_owned()),
                sha: Set(c.sha.clone()),
                author_name: Set(c.author_name.clone()),
                author_email_key: Set(c.author_email_key.clone()),
                authored_at: Set(c.authored_at),
                authored_day: Set(c.authored_day.clone()),
                summary: Set(c.summary.clone()),
            });
            commit_index::Entity::insert_many(rows)
                .on_conflict_do_nothing_on([
                    commit_index::Column::RepoId,
                    commit_index::Column::Sha,
                ])
                .exec(&txn)
                .await?;
        }
        let total = commit_index::Entity::find()
            .filter(commit_index::Column::RepoId.eq(repo_id))
            .count(&txn)
            .await? as i64;
        let scan = repo_scans::ActiveModel {
            repo_id: Set(repo_id.to_owned()),
            branch: Set(branch.to_owned()),
            head: Set(head.to_owned()),
            commits: Set(total),
            scanned_at: Set(Utc::now()),
        };
        repo_scans::Entity::insert(scan)
            .on_conflict(
                OnConflict::column(repo_scans::Column::RepoId)
                    .update_columns([
                        repo_scans::Column::Branch,
                        repo_scans::Column::Head,
                        repo_scans::Column::Commits,
                        repo_scans::Column::ScannedAt,
                    ])
                    .to_owned(),
            )
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(())
    }

    /// Live repositories whose index is missing or was read from a branch that is no longer
    /// the default: what the commit index still has to read.
    pub async fn repos_needing_index(&self) -> Result<Vec<String>, Error> {
        let scans: std::collections::HashMap<String, String> = repo_scans::Entity::find()
            .all(&self.db)
            .await?
            .into_iter()
            .map(|s| (s.repo_id, s.branch))
            .collect();
        Ok(repos::Entity::find()
            .filter(repos::Column::DeletedAt.is_null())
            .order_by_asc(repos::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .filter(|r| scans.get(&r.id) != Some(&r.default_branch))
            .map(|r| r.id)
            .collect())
    }

    /// Forgets a repository's index (its default branch was deleted).
    pub async fn forget_commit_index(&self, repo_id: &str) -> Result<(), Error> {
        let txn = self.db.begin().await?;
        commit_index::Entity::delete_many()
            .filter(commit_index::Column::RepoId.eq(repo_id))
            .exec(&txn)
            .await?;
        repo_scans::Entity::delete_by_id(repo_id.to_owned())
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(())
    }

    /// The account's verified emails, as keys: the ones its commits are recognised by.
    pub async fn verified_email_keys(&self, user_id: &str) -> Result<Vec<String>, Error> {
        Ok(emails::Entity::find()
            .filter(emails::Column::UserId.eq(user_id))
            .filter(emails::Column::VerifiedAt.is_not_null())
            .all(&self.db)
            .await?
            .into_iter()
            .map(|e| e.address_key)
            .collect())
    }

    /// Commits by any of `email_keys` authored in `[from, to)`, newest first, at most `limit`.
    pub async fn commits_by_emails(
        &self,
        email_keys: &[String],
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<AuthoredCommit>, Error> {
        if email_keys.is_empty() {
            return Ok(Vec::new());
        }
        Ok(commit_index::Entity::find()
            .filter(commit_index::Column::AuthorEmailKey.is_in(email_keys.iter().cloned()))
            .filter(commit_index::Column::AuthoredAt.gte(from))
            .filter(commit_index::Column::AuthoredAt.lt(to))
            .order_by_desc(commit_index::Column::AuthoredAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| AuthoredCommit {
                repo_id: m.repo_id,
                sha: m.sha,
                authored_at: m.authored_at,
                authored_day: m.authored_day,
                summary: m.summary,
            })
            .collect())
    }

    /// Change requests `user_id` opened in `[from, to)`, newest first.
    pub async fn change_requests_opened_by(
        &self,
        user_id: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<CrActivity>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::AuthorId.eq(user_id))
            .filter(change_requests::Column::CreatedAt.gte(from))
            .filter(change_requests::Column::CreatedAt.lt(to))
            .order_by_desc(change_requests::Column::CreatedAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| CrActivity {
                repo_id: m.repo_id,
                number: m.number,
                title: m.title,
                state: m.state,
                at: m.created_at,
            })
            .collect())
    }

    /// Change requests `user_id` merged in `[from, to)`, newest first.
    pub async fn change_requests_merged_by(
        &self,
        user_id: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<CrActivity>, Error> {
        Ok(change_requests::Entity::find()
            .filter(change_requests::Column::MergedById.eq(user_id))
            .filter(change_requests::Column::MergedAt.gte(from))
            .filter(change_requests::Column::MergedAt.lt(to))
            .order_by_desc(change_requests::Column::MergedAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .filter_map(|m| {
                Some(CrActivity {
                    at: m.merged_at?,
                    repo_id: m.repo_id,
                    number: m.number,
                    title: m.title,
                    state: m.state,
                })
            })
            .collect())
    }

    /// Reviews `user_id` gave in `[from, to)`, newest first, with the change request's title.
    pub async fn reviews_by(
        &self,
        user_id: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<ReviewActivity>, Error> {
        let reviews = cr_reviews::Entity::find()
            .filter(cr_reviews::Column::AuthorId.eq(user_id))
            .filter(cr_reviews::Column::CreatedAt.gte(from))
            .filter(cr_reviews::Column::CreatedAt.lt(to))
            .order_by_desc(cr_reviews::Column::CreatedAt)
            .limit(limit)
            .all(&self.db)
            .await?;
        if reviews.is_empty() {
            return Ok(Vec::new());
        }
        let crs: std::collections::HashMap<String, change_requests::Model> =
            change_requests::Entity::find()
                .filter(change_requests::Column::Id.is_in(reviews.iter().map(|r| r.cr_id.clone())))
                .all(&self.db)
                .await?
                .into_iter()
                .map(|c| (c.id.clone(), c))
                .collect();
        Ok(reviews
            .into_iter()
            .filter_map(|r| {
                let cr = crs.get(&r.cr_id)?;
                Some(ReviewActivity {
                    repo_id: cr.repo_id.clone(),
                    number: cr.number,
                    title: cr.title.clone(),
                    verdict: r.verdict,
                    at: r.created_at,
                })
            })
            .collect())
    }
}
