//! Runners (HAL-1612): registration tokens, the runners registered with them, and what each is
//! doing. Secrets are stored only as SHA-256; the callers hash them.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, sea_query::Expr,
};

use crate::{
    Error, Store,
    entity::{repos, run_jobs, runner_registrations, runners},
    new_id,
    runs::JobStatus,
};

/// Whose jobs a runner takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunnerScope {
    /// Every repository the account owns.
    Account { owner_id: String },
    /// One repository.
    Repo { owner_id: String, repo_id: String },
}

impl RunnerScope {
    pub fn owner_id(&self) -> &str {
        match self {
            RunnerScope::Account { owner_id } | RunnerScope::Repo { owner_id, .. } => owner_id,
        }
    }

    pub fn repo_id(&self) -> Option<&str> {
        match self {
            RunnerScope::Account { .. } => None,
            RunnerScope::Repo { repo_id, .. } => Some(repo_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runner {
    pub id: String,
    pub scope: RunnerScope,
    pub name: String,
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
    pub draining: bool,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// The job it is running now, if any.
    pub job_id: Option<String>,
}

/// A job no runner has taken yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingJob {
    pub id: String,
    /// Attempts so far (a requeued job has had one).
    pub attempt: i32,
    pub repo_id: String,
    pub labels: Vec<String>,
    pub queued_at: DateTime<Utc>,
}

/// What a runner says about itself when it registers.
#[derive(Debug, Clone)]
pub struct NewRunner {
    pub name: String,
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
    pub credential_hash: String,
}

fn runner(m: runners::Model, job_id: Option<String>) -> Runner {
    Runner {
        scope: match m.repo_id {
            Some(repo_id) => RunnerScope::Repo {
                owner_id: m.owner_id,
                repo_id,
            },
            None => RunnerScope::Account {
                owner_id: m.owner_id,
            },
        },
        labels: serde_json::from_str(&m.labels).unwrap_or_default(),
        id: m.id,
        name: m.name,
        os: m.os,
        arch: m.arch,
        version: m.version,
        draining: m.draining,
        created_at: m.created_at,
        last_seen_at: m.last_seen_at,
        job_id,
    }
}

impl Store {
    /// Records a registration token (its hash) that registers one runner in `scope` until
    /// `expires_at`.
    pub async fn create_runner_registration(
        &self,
        scope: &RunnerScope,
        created_by: &str,
        token_hash: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<String, Error> {
        let id = new_id();
        runner_registrations::ActiveModel {
            id: Set(id.clone()),
            token_hash: Set(token_hash.to_owned()),
            owner_id: Set(scope.owner_id().to_owned()),
            repo_id: Set(scope.repo_id().map(str::to_owned)),
            created_by: Set(created_by.to_owned()),
            created_at: Set(Utc::now()),
            expires_at: Set(expires_at),
            used_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(id)
    }

    /// Trades a registration token (by hash) for a runner, once: `None` when the token is
    /// unknown, used or expired. Using it and creating the runner happen together or not at all.
    pub async fn redeem_runner_registration(
        &self,
        token_hash: &str,
        new: NewRunner,
    ) -> Result<Option<Runner>, Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        let Some(reg) = runner_registrations::Entity::find()
            .filter(runner_registrations::Column::TokenHash.eq(token_hash))
            .one(&txn)
            .await?
        else {
            return Ok(None);
        };
        // Used at most once: the update only matches while it is unused and unexpired.
        let used = runner_registrations::Entity::update_many()
            .col_expr(runner_registrations::Column::UsedAt, Expr::value(now))
            .filter(runner_registrations::Column::Id.eq(reg.id.as_str()))
            .filter(runner_registrations::Column::UsedAt.is_null())
            .filter(runner_registrations::Column::ExpiresAt.gt(now))
            .exec(&txn)
            .await?
            .rows_affected
            == 1;
        if !used {
            txn.rollback().await?;
            return Ok(None);
        }
        let m = runners::ActiveModel {
            id: Set(new_id()),
            owner_id: Set(reg.owner_id),
            repo_id: Set(reg.repo_id),
            name: Set(new.name),
            labels: Set(serde_json::to_string(&new.labels).expect("serialises")),
            credential_hash: Set(new.credential_hash),
            os: Set(new.os),
            arch: Set(new.arch),
            version: Set(new.version),
            draining: Set(false),
            created_at: Set(now),
            last_seen_at: Set(Some(now)),
        }
        .insert(&txn)
        .await?;
        txn.commit().await?;
        Ok(Some(runner(m, None)))
    }

    /// The jobs `runner_id` holds now: running, leased to it.
    pub async fn jobs_held_by(&self, runner_id: &str) -> Result<Vec<String>, Error> {
        Ok(run_jobs::Entity::find()
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|j| j.id)
            .collect())
    }

    async fn job_of(&self, runner_id: &str) -> Result<Option<String>, Error> {
        Ok(run_jobs::Entity::find()
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .one(&self.db)
            .await?
            .map(|j| j.id))
    }

    pub async fn runner_by_credential_hash(&self, hash: &str) -> Result<Option<Runner>, Error> {
        let Some(m) = runners::Entity::find()
            .filter(runners::Column::CredentialHash.eq(hash))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let job = self.job_of(&m.id).await?;
        Ok(Some(runner(m, job)))
    }

    pub async fn runner_by_id(&self, id: &str) -> Result<Option<Runner>, Error> {
        let Some(m) = runners::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let job = self.job_of(&m.id).await?;
        Ok(Some(runner(m, job)))
    }

    /// An account's runners: its own, and those of its repositories. Newest first.
    pub async fn runners_of_owner(&self, owner_id: &str) -> Result<Vec<Runner>, Error> {
        let rows = runners::Entity::find()
            .filter(runners::Column::OwnerId.eq(owner_id))
            .order_by_desc(runners::Column::CreatedAt)
            .all(&self.db)
            .await?;
        self.with_jobs(rows).await
    }

    /// The runners that can take a repository's jobs: its own, and its owner's account runners.
    pub async fn runners_for_repo(
        &self,
        repo_id: &str,
        owner_id: &str,
    ) -> Result<Vec<Runner>, Error> {
        let rows = runners::Entity::find()
            .filter(runners::Column::OwnerId.eq(owner_id))
            .filter(
                sea_orm::Condition::any()
                    .add(runners::Column::RepoId.eq(repo_id))
                    .add(runners::Column::RepoId.is_null()),
            )
            .order_by_desc(runners::Column::CreatedAt)
            .all(&self.db)
            .await?;
        self.with_jobs(rows).await
    }

    async fn with_jobs(&self, rows: Vec<runners::Model>) -> Result<Vec<Runner>, Error> {
        let mut out = Vec::with_capacity(rows.len());
        for m in rows {
            let job = self.job_of(&m.id).await?;
            out.push(runner(m, job));
        }
        Ok(out)
    }

    /// The repositories a runner takes jobs from: its one (while it is not deleted), or every live
    /// one its account owns.
    pub async fn runner_repos(&self, scope: &RunnerScope) -> Result<Vec<String>, Error> {
        match scope {
            // Nothing once the repository is deleted: its queued jobs are not for running.
            RunnerScope::Repo { repo_id, .. } => Ok(repos::Entity::find_by_id(repo_id.clone())
                .filter(repos::Column::DeletedAt.is_null())
                .one(&self.db)
                .await?
                .map(|r| vec![r.id])
                .unwrap_or_default()),
            RunnerScope::Account { owner_id } => Ok(repos::Entity::find()
                .filter(repos::Column::OwnerId.eq(owner_id.as_str()))
                .filter(repos::Column::DeletedAt.is_null())
                .all(&self.db)
                .await?
                .into_iter()
                .map(|r| r.id)
                .collect()),
        }
    }

    /// Jobs in `owner_id`'s live repositories that were queued between `from` and `to` and still
    /// wait: work no runner has taken. Oldest first, a page of at most `limit` after `after`
    /// (the last page's final `(queued_at, id)`), so any number of them can be gone through.
    pub async fn waiting_jobs(
        &self,
        owner_id: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        after: Option<&(DateTime<Utc>, String)>,
        limit: u64,
    ) -> Result<Vec<WaitingJob>, Error> {
        use crate::entity::runs;
        use sea_orm::{Condition, QuerySelect, sea_query::Query};
        let live = Query::select()
            .column(repos::Column::Id)
            .from(repos::Entity)
            .and_where(repos::Column::OwnerId.eq(owner_id))
            .and_where(repos::Column::DeletedAt.is_null())
            .to_owned();
        let runs_of = Query::select()
            .column(runs::Column::Id)
            .from(runs::Entity)
            .and_where(runs::Column::RepoId.in_subquery(live))
            .to_owned();
        let mut q = run_jobs::Entity::find()
            .filter(run_jobs::Column::Status.eq(JobStatus::Queued.as_str()))
            .filter(run_jobs::Column::QueuedAt.gte(from))
            .filter(run_jobs::Column::QueuedAt.lt(to))
            .filter(run_jobs::Column::RunId.in_subquery(runs_of))
            .order_by_asc(run_jobs::Column::QueuedAt)
            .order_by_asc(run_jobs::Column::Id)
            .limit(limit);
        if let Some((at, id)) = after {
            q = q.filter(
                Condition::any()
                    .add(run_jobs::Column::QueuedAt.gt(*at))
                    .add(
                        Condition::all()
                            .add(run_jobs::Column::QueuedAt.eq(*at))
                            .add(run_jobs::Column::Id.gt(id.as_str())),
                    ),
            );
        }
        let jobs = q.all(&self.db).await?;
        let run_ids: Vec<String> = jobs.iter().map(|j| j.run_id.clone()).collect();
        let repo_of: std::collections::HashMap<String, String> = runs::Entity::find()
            .filter(runs::Column::Id.is_in(run_ids))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|r| (r.id, r.repo_id))
            .collect();
        Ok(jobs
            .into_iter()
            .filter_map(|j| {
                Some(WaitingJob {
                    attempt: j.attempt,
                    repo_id: repo_of.get(&j.run_id)?.clone(),
                    labels: serde_json::from_str(&j.labels).unwrap_or_default(),
                    queued_at: j.queued_at?,
                    id: j.id,
                })
            })
            .collect())
    }

    /// Records that the runner checked in, and what it says it is now.
    pub async fn touch_runner(
        &self,
        id: &str,
        labels: &[String],
        os: &str,
        arch: &str,
        version: &str,
    ) -> Result<(), Error> {
        runners::Entity::update_many()
            .col_expr(runners::Column::LastSeenAt, Expr::value(Utc::now()))
            .col_expr(
                runners::Column::Labels,
                Expr::value(serde_json::to_string(labels).expect("serialises")),
            )
            .col_expr(runners::Column::Os, Expr::value(os))
            .col_expr(runners::Column::Arch, Expr::value(arch))
            .col_expr(runners::Column::Version, Expr::value(version))
            .filter(runners::Column::Id.eq(id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Whether the runner has started a job since `since`: proof a machine it runs on did work.
    pub async fn runner_started_job_since(
        &self,
        runner_id: &str,
        since: DateTime<Utc>,
    ) -> Result<bool, Error> {
        Ok(run_jobs::Entity::find()
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::StartedAt.gte(since))
            .one(&self.db)
            .await?
            .is_some())
    }

    /// Sets when a runner was last seen: for tests of what happens when one goes quiet.
    pub async fn set_runner_last_seen(&self, id: &str, at: DateTime<Utc>) -> Result<(), Error> {
        runners::Entity::update_many()
            .col_expr(runners::Column::LastSeenAt, Expr::value(at))
            .filter(runners::Column::Id.eq(id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    pub async fn set_runner_draining(&self, id: &str, draining: bool) -> Result<(), Error> {
        runners::Entity::update_many()
            .col_expr(runners::Column::Draining, Expr::value(draining))
            .filter(runners::Column::Id.eq(id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Removes a runner. Its credential stops working at once, and a job it held goes back in
    /// the queue. Returns the ids of the runs changed.
    pub async fn delete_runner(&self, id: &str) -> Result<Vec<String>, Error> {
        runners::Entity::delete_by_id(id.to_owned())
            .exec(&self.db)
            .await?;
        self.release_runner(id).await
    }
}
