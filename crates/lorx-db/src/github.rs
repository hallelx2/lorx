//! GitHub App CI bridge: repository links, webhook deliveries and Check Run ids.

use chrono::{DateTime, Duration, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, ExprTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select, Set, SqlErr,
    sea_query::{Expr, OnConflict},
};

use crate::{
    Error, Store,
    entity::{
        github_check_runs, github_deliveries, github_deployments, github_external_checks,
        github_installation_members, github_installations, github_pr_comments, github_pulls,
        github_repo_links, repos,
    },
    new_id,
};

/// A Lorx repository linked to a GitHub repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepoLink {
    pub id: String,
    pub repo_id: String,
    pub github_owner: String,
    pub github_name: String,
    pub installation_id: i64,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Since when the App cannot reach the GitHub repository. No runs start while set.
    pub access_lost_at: Option<DateTime<Utc>>,
}

/// An installation of the GitHub App on a GitHub account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubInstallation {
    pub installation_id: i64,
    pub account_id: i64,
    pub account_login: String,
    /// `User` or `Organization`, as GitHub says.
    pub account_type: String,
    pub suspended_at: Option<DateTime<Utc>>,
    pub removed_at: Option<DateTime<Utc>>,
}

/// What GitHub says about an installation that exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewGithubInstallation {
    pub installation_id: i64,
    pub account_id: i64,
    pub account_login: String,
    pub account_type: String,
    pub suspended_at: Option<DateTime<Utc>>,
}

/// Fields for creating or replacing a link.
pub struct NewGithubRepoLink<'a> {
    pub repo_id: &'a str,
    pub github_owner: &'a str,
    pub github_name: &'a str,
    pub installation_id: i64,
    pub enabled: bool,
}

/// A stored webhook delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubDelivery {
    pub id: String,
    pub event: String,
    pub payload: String,
    pub status: String,
    pub attempts: i32,
    pub received_at: DateTime<Utc>,
    pub processed_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub next_attempt_at: Option<DateTime<Utc>>,
}

/// Whether claiming a delivery id is the first time it was seen, a retry of unfinished
/// work, or a duplicate of one already handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryClaim {
    Fresh,
    Retry,
    Duplicate,
}

/// The GitHub Check Run recorded for a Lorx run, including the GitHub repository it
/// was created on so later updates stay on that repository if the link is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubCheckRun {
    pub run_id: String,
    pub check_run_id: i64,
    pub github_owner: String,
    pub github_name: String,
    pub installation_id: i64,
    pub head_sha: String,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// The GitHub comment Lorx keeps for one pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubPrComment {
    pub id: String,
    pub github_owner: String,
    pub github_name: String,
    pub pull_number: i64,
    pub installation_id: i64,
    pub comment_id: Option<i64>,
    pub head_sha: String,
    pub body: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Fields for recording or updating a Check Run.
pub struct NewGithubCheckRun<'a> {
    pub run_id: &'a str,
    pub check_run_id: i64,
    pub github_owner: &'a str,
    pub github_name: &'a str,
    pub installation_id: i64,
    pub head_sha: &'a str,
    pub name: &'a str,
    pub status: &'a str,
    pub conclusion: Option<&'a str>,
}

/// A check run or commit status from another GitHub App.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubExternalCheck {
    pub id: String,
    pub repo_id: String,
    pub head_sha: String,
    pub kind: String,
    pub external_id: i64,
    pub name: String,
    pub provider: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
    pub html_url: Option<String>,
    pub description: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Fields for recording or updating an external check.
pub struct NewGithubExternalCheck<'a> {
    pub repo_id: &'a str,
    pub head_sha: &'a str,
    pub kind: &'a str,
    pub external_id: i64,
    pub name: &'a str,
    pub provider: &'a str,
    pub status: &'a str,
    pub conclusion: Option<&'a str>,
    pub details_url: Option<&'a str>,
    pub html_url: Option<&'a str>,
    pub description: Option<&'a str>,
}

/// A deployment GitHub reported for a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubDeployment {
    pub id: String,
    pub repo_id: String,
    pub head_sha: String,
    pub deployment_id: i64,
    pub environment: String,
    pub provider: String,
    pub status: String,
    pub environment_url: Option<String>,
    pub log_url: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Fields for recording or updating a deployment.
pub struct NewGithubDeployment<'a> {
    pub repo_id: &'a str,
    pub head_sha: &'a str,
    pub deployment_id: i64,
    pub environment: &'a str,
    pub provider: &'a str,
    pub status: &'a str,
    pub environment_url: Option<&'a str>,
    pub log_url: Option<&'a str>,
}

/// Title, body and branch of a GitHub pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubPull {
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub body: String,
    pub head_ref: String,
    pub head_sha: String,
    pub updated_at: DateTime<Utc>,
}

/// Fields for recording a GitHub pull request's text.
pub struct NewGithubPull<'a> {
    pub repo_id: &'a str,
    pub number: i64,
    pub title: &'a str,
    pub body: &'a str,
    pub head_ref: &'a str,
    pub head_sha: &'a str,
}

fn ascii_key(s: &str) -> Option<String> {
    s.is_ascii().then(|| s.to_ascii_lowercase())
}

fn link(m: github_repo_links::Model) -> GithubRepoLink {
    GithubRepoLink {
        id: m.id,
        repo_id: m.repo_id,
        github_owner: m.github_owner,
        github_name: m.github_name,
        installation_id: m.installation_id,
        enabled: m.enabled,
        created_at: m.created_at,
        updated_at: m.updated_at,
        access_lost_at: m.access_lost_at,
    }
}

fn installation(m: github_installations::Model) -> GithubInstallation {
    GithubInstallation {
        installation_id: m.installation_id,
        account_id: m.account_id,
        account_login: m.account_login,
        account_type: m.account_type,
        suspended_at: m.suspended_at,
        removed_at: m.removed_at,
    }
}

fn payload_repo(payload: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    let owner = v.pointer("/repository/owner/login")?.as_str()?;
    let name = v.pointer("/repository/name")?.as_str()?;
    Some((owner.to_ascii_lowercase(), name.to_ascii_lowercase()))
}

fn delivery(m: github_deliveries::Model) -> GithubDelivery {
    GithubDelivery {
        id: m.id,
        event: m.event,
        payload: m.payload,
        status: m.status,
        attempts: m.attempts,
        received_at: m.received_at,
        processed_at: m.processed_at,
        error: m.error,
        next_attempt_at: m.next_attempt_at,
    }
}

fn pr_comment(m: github_pr_comments::Model) -> GithubPrComment {
    GithubPrComment {
        id: m.id,
        github_owner: m.github_owner,
        github_name: m.github_name,
        pull_number: m.pull_number,
        installation_id: m.installation_id,
        comment_id: m.comment_id,
        head_sha: m.head_sha,
        body: m.body,
        updated_at: m.updated_at,
    }
}

fn status_rank(status: &str) -> u8 {
    match status {
        "queued" | "pending" | "requested" | "waiting" => 0,
        "in_progress" | "in_progressing" => 1,
        _ => 2,
    }
}

fn external_check(m: github_external_checks::Model) -> GithubExternalCheck {
    GithubExternalCheck {
        id: m.id,
        repo_id: m.repo_id,
        head_sha: m.head_sha,
        kind: m.kind,
        external_id: m.external_id,
        name: m.name,
        provider: m.provider,
        status: m.status,
        conclusion: m.conclusion,
        details_url: m.details_url,
        html_url: m.html_url,
        description: m.description,
        updated_at: m.updated_at,
    }
}

fn deployment(m: github_deployments::Model) -> GithubDeployment {
    GithubDeployment {
        id: m.id,
        repo_id: m.repo_id,
        head_sha: m.head_sha,
        deployment_id: m.deployment_id,
        environment: m.environment,
        provider: m.provider,
        status: m.status,
        environment_url: m.environment_url,
        log_url: m.log_url,
        updated_at: m.updated_at,
    }
}

fn pull(m: github_pulls::Model) -> GithubPull {
    GithubPull {
        id: m.id,
        repo_id: m.repo_id,
        number: m.number,
        title: m.title,
        body: m.body,
        head_ref: m.head_ref,
        head_sha: m.head_sha,
        updated_at: m.updated_at,
    }
}

fn check_run(m: github_check_runs::Model) -> GithubCheckRun {
    GithubCheckRun {
        run_id: m.run_id,
        check_run_id: m.check_run_id,
        github_owner: m.github_owner,
        github_name: m.github_name,
        installation_id: m.installation_id,
        head_sha: m.head_sha,
        name: m.name,
        status: m.status,
        conclusion: m.conclusion,
        updated_at: m.updated_at,
    }
}

/// Installations still on GitHub that a user has proved access to.
fn reached_by(user_id: &str) -> Select<github_installations::Entity> {
    let proven = github_installation_members::Entity::find()
        .select_only()
        .column(github_installation_members::Column::InstallationId)
        .filter(github_installation_members::Column::UserId.eq(user_id))
        .into_query();
    github_installations::Entity::find()
        .filter(github_installations::Column::InstallationId.in_subquery(proven))
        .filter(github_installations::Column::RemovedAt.is_null())
}

impl Store {
    /// Creates or replaces the GitHub link for a Lorx repository. Fails with
    /// [`Error::GithubRepoTaken`] when that GitHub repository is already linked to another
    /// Lorx repository.
    pub async fn put_github_link(
        &self,
        new: NewGithubRepoLink<'_>,
    ) -> Result<GithubRepoLink, Error> {
        let owner_key = ascii_key(new.github_owner).ok_or(Error::GithubRepoTaken)?;
        let name_key = ascii_key(new.github_name).ok_or(Error::GithubRepoTaken)?;
        if let Some(other) = self
            .github_link_by_github(new.github_owner, new.github_name)
            .await?
            && other.repo_id != new.repo_id
        {
            return Err(Error::GithubRepoTaken);
        }
        let txn = self.begin_write().await?;
        // The same hold as `connect_github_repo`, so the two never mix their halves of a row.
        if !self.hold_repo(&txn, new.repo_id).await? {
            return Err(Error::RepoGone);
        }
        let now = Utc::now();
        if let Some(existing) = github_repo_links::Entity::find()
            .filter(github_repo_links::Column::RepoId.eq(new.repo_id))
            .one(&txn)
            .await?
        {
            let mut active: github_repo_links::ActiveModel = existing.into();
            active.github_owner = Set(new.github_owner.to_owned());
            active.github_name = Set(new.github_name.to_owned());
            active.github_owner_key = Set(owner_key);
            active.github_name_key = Set(name_key);
            active.installation_id = Set(new.installation_id);
            active.enabled = Set(new.enabled);
            active.updated_at = Set(now);
            active.access_lost_at = Set(None);
            let updated = active.update(&txn).await.map_err(|e| match e.sql_err() {
                Some(SqlErr::UniqueConstraintViolation(_)) => Error::GithubRepoTaken,
                _ => e.into(),
            })?;
            txn.commit().await?;
            return Ok(link(updated));
        }
        let inserted = github_repo_links::ActiveModel {
            id: Set(new_id()),
            repo_id: Set(new.repo_id.to_owned()),
            github_owner: Set(new.github_owner.to_owned()),
            github_name: Set(new.github_name.to_owned()),
            github_owner_key: Set(owner_key),
            github_name_key: Set(name_key),
            installation_id: Set(new.installation_id),
            enabled: Set(new.enabled),
            created_at: Set(now),
            updated_at: Set(now),
            access_lost_at: Set(None),
        }
        .insert(&txn)
        .await
        .map_err(|e| match e.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => Error::GithubRepoTaken,
            _ => e.into(),
        })?;
        txn.commit().await?;
        Ok(link(inserted))
    }

    /// Links a Lorx repository that runs nothing else, or connects the same link again. Never
    /// replaces a link to a different GitHub repository ([`Error::RepoAlreadyLinked`]), and
    /// connecting again leaves the owner's pause as it was.
    pub async fn connect_github_repo(
        &self,
        new: NewGithubRepoLink<'_>,
    ) -> Result<GithubRepoLink, Error> {
        let owner_key = ascii_key(new.github_owner).ok_or(Error::GithubRepoTaken)?;
        let name_key = ascii_key(new.github_name).ok_or(Error::GithubRepoTaken)?;
        let txn = self.begin_write().await?;
        // One at a time per repository, and never on one being thrown away meanwhile.
        if !self.hold_repo(&txn, new.repo_id).await? {
            return Err(Error::RepoGone);
        }
        let now = Utc::now();
        let existing = github_repo_links::Entity::find()
            .filter(github_repo_links::Column::RepoId.eq(new.repo_id))
            .one(&txn)
            .await?;
        let saved = match existing {
            Some(l) if l.github_owner_key == owner_key && l.github_name_key == name_key => {
                let mut active: github_repo_links::ActiveModel = l.into();
                active.github_owner = Set(new.github_owner.to_owned());
                active.github_name = Set(new.github_name.to_owned());
                active.installation_id = Set(new.installation_id);
                active.updated_at = Set(now);
                active.access_lost_at = Set(None);
                active.update(&txn).await?
            }
            Some(_) => return Err(Error::RepoAlreadyLinked),
            None => github_repo_links::ActiveModel {
                id: Set(new_id()),
                repo_id: Set(new.repo_id.to_owned()),
                github_owner: Set(new.github_owner.to_owned()),
                github_name: Set(new.github_name.to_owned()),
                github_owner_key: Set(owner_key),
                github_name_key: Set(name_key),
                installation_id: Set(new.installation_id),
                enabled: Set(new.enabled),
                created_at: Set(now),
                updated_at: Set(now),
                access_lost_at: Set(None),
            }
            .insert(&txn)
            .await
            .map_err(|e| match e.sql_err() {
                Some(SqlErr::UniqueConstraintViolation(_)) => Error::GithubRepoTaken,
                _ => e.into(),
            })?,
        };
        txn.commit().await?;
        Ok(link(saved))
    }

    /// Throws away a repository made for a link that was then refused, unless something else
    /// linked it meanwhile. Whether it was thrown away.
    pub async fn discard_unlinked_repo(&self, repo_id: &str) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        if !self.hold_repo(&txn, repo_id).await? {
            return Ok(false);
        }
        let linked = github_repo_links::Entity::find()
            .filter(github_repo_links::Column::RepoId.eq(repo_id))
            .one(&txn)
            .await?
            .is_some();
        if linked {
            return Ok(false);
        }
        let now = Utc::now();
        repos::Entity::update_many()
            .col_expr(repos::Column::DeletedAt, Expr::value(now))
            .col_expr(repos::Column::PurgeAfter, Expr::value(now))
            .col_expr(repos::Column::UpdatedAt, Expr::value(now))
            .filter(repos::Column::Id.eq(repo_id))
            .filter(repos::Column::DeletedAt.is_null())
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(true)
    }

    /// Holds a repository's row until `txn` ends. False when it is gone. SQLite has one writer
    /// at a time already (begin_write).
    async fn hold_repo(&self, txn: &DatabaseTransaction, repo_id: &str) -> Result<bool, Error> {
        let mut q = repos::Entity::find_by_id(repo_id.to_owned());
        if self.backend() == crate::Backend::Postgres {
            q = q.lock_exclusive();
        }
        Ok(q.one(txn).await?.is_some_and(|r| r.deleted_at.is_none()))
    }

    /// The GitHub link for a Lorx repository, if any.
    /// Every GitHub link, for copying visibility after a restart.
    pub async fn github_links(&self) -> Result<Vec<GithubRepoLink>, Error> {
        Ok(github_repo_links::Entity::find()
            .all(&self.db)
            .await?
            .into_iter()
            .map(link)
            .collect())
    }

    pub async fn github_link_by_repo(
        &self,
        repo_id: &str,
    ) -> Result<Option<GithubRepoLink>, Error> {
        Ok(github_repo_links::Entity::find()
            .filter(github_repo_links::Column::RepoId.eq(repo_id))
            .one(&self.db)
            .await?
            .map(link))
    }

    /// The Lorx link for a GitHub `owner/name`, matching ASCII case-insensitively.
    pub async fn github_link_by_github(
        &self,
        owner: &str,
        name: &str,
    ) -> Result<Option<GithubRepoLink>, Error> {
        let (Some(owner_key), Some(name_key)) = (ascii_key(owner), ascii_key(name)) else {
            return Ok(None);
        };
        Ok(github_repo_links::Entity::find()
            .filter(github_repo_links::Column::GithubOwnerKey.eq(owner_key))
            .filter(github_repo_links::Column::GithubNameKey.eq(name_key))
            .one(&self.db)
            .await?
            .map(link))
    }

    /// Removes the GitHub link for a Lorx repository. Whether one was there.
    pub async fn delete_github_link(&self, repo_id: &str) -> Result<bool, Error> {
        let n = github_repo_links::Entity::delete_many()
            .filter(github_repo_links::Column::RepoId.eq(repo_id))
            .exec(&self.db)
            .await?
            .rows_affected;
        Ok(n > 0)
    }

    /// Records an installation GitHub says exists, clearing an earlier removal.
    pub async fn put_github_installation(&self, new: &NewGithubInstallation) -> Result<(), Error> {
        use github_installations::Column as C;
        let now = Utc::now();
        github_installations::Entity::insert(github_installations::ActiveModel {
            installation_id: Set(new.installation_id),
            account_id: Set(new.account_id),
            account_login: Set(new.account_login.clone()),
            account_type: Set(new.account_type.clone()),
            suspended_at: Set(new.suspended_at),
            removed_at: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .on_conflict(
            OnConflict::column(C::InstallationId)
                .update_columns([
                    C::AccountId,
                    C::AccountLogin,
                    C::AccountType,
                    C::SuspendedAt,
                    C::RemovedAt,
                    C::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec_without_returning(&self.db)
        .await?;
        Ok(())
    }

    /// Marks an installation removed from GitHub. Unknown or already removed ones are left alone.
    pub async fn remove_github_installation(&self, installation_id: i64) -> Result<(), Error> {
        let now = Utc::now();
        github_installations::Entity::update_many()
            .col_expr(
                github_installations::Column::RemovedAt,
                Expr::value(Some(now)),
            )
            .col_expr(github_installations::Column::UpdatedAt, Expr::value(now))
            .filter(github_installations::Column::InstallationId.eq(installation_id))
            .filter(github_installations::Column::RemovedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// An installation by its GitHub id, removed ones included.
    pub async fn github_installation(
        &self,
        installation_id: i64,
    ) -> Result<Option<GithubInstallation>, Error> {
        Ok(github_installations::Entity::find_by_id(installation_id)
            .one(&self.db)
            .await?
            .map(installation))
    }

    /// Records that a user proved they administer a repository in an installation.
    pub async fn prove_github_installation(
        &self,
        user_id: &str,
        installation_id: i64,
    ) -> Result<(), Error> {
        use github_installation_members::Column as C;
        github_installation_members::Entity::insert(github_installation_members::ActiveModel {
            user_id: Set(user_id.to_owned()),
            installation_id: Set(installation_id),
            proven_at: Set(Utc::now()),
        })
        .on_conflict(
            OnConflict::columns([C::UserId, C::InstallationId])
                .update_column(C::ProvenAt)
                .to_owned(),
        )
        .exec_without_returning(&self.db)
        .await?;
        Ok(())
    }

    /// The installations a user has proved access to that are still installed, by account name:
    /// the first 100. [`Self::github_installation_of`] finds any of them.
    pub async fn github_installations_of(
        &self,
        user_id: &str,
    ) -> Result<Vec<GithubInstallation>, Error> {
        Ok(reached_by(user_id)
            .order_by_asc(github_installations::Column::AccountLogin)
            .limit(100)
            .all(&self.db)
            .await?
            .into_iter()
            .map(installation)
            .collect())
    }

    /// One installation, if the user has proved access to it and it is still installed.
    pub async fn github_installation_of(
        &self,
        user_id: &str,
        installation_id: i64,
    ) -> Result<Option<GithubInstallation>, Error> {
        Ok(reached_by(user_id)
            .filter(github_installations::Column::InstallationId.eq(installation_id))
            .one(&self.db)
            .await?
            .map(installation))
    }

    /// The repository links that use an installation.
    pub async fn github_links_by_installation(
        &self,
        installation_id: i64,
    ) -> Result<Vec<GithubRepoLink>, Error> {
        Ok(github_repo_links::Entity::find()
            .filter(github_repo_links::Column::InstallationId.eq(installation_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(link)
            .collect())
    }

    /// Records whether the App can reach the repository `asked` names. Keeps the time access was
    /// first lost, and does nothing if the link now names another repository or installation:
    /// the answer is not about that one. Whether it changed.
    pub async fn set_github_link_access(
        &self,
        asked: &GithubRepoLink,
        reachable: bool,
    ) -> Result<bool, Error> {
        use github_repo_links::Column as C;
        let from = if reachable {
            C::AccessLostAt.is_not_null()
        } else {
            C::AccessLostAt.is_null()
        };
        let n = github_repo_links::Entity::update_many()
            .col_expr(C::AccessLostAt, Expr::value((!reachable).then(Utc::now)))
            .filter(C::Id.eq(asked.id.as_str()))
            .filter(C::InstallationId.eq(asked.installation_id))
            .filter(C::GithubOwnerKey.eq(asked.github_owner.to_ascii_lowercase()))
            .filter(C::GithubNameKey.eq(asked.github_name.to_ascii_lowercase()))
            .filter(from)
            .exec(&self.db)
            .await?
            .rows_affected;
        Ok(n > 0)
    }

    /// Records a webhook delivery. A delivery already marked `done` is a duplicate; one
    /// still `pending` or `failed` is a retry. An `exhausted` delivery is requeued when
    /// GitHub redelivers the same id.
    pub async fn claim_github_delivery(
        &self,
        id: &str,
        event: &str,
        payload: &str,
    ) -> Result<DeliveryClaim, Error> {
        if let Some(existing) = github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        {
            return self.claim_existing_delivery(existing).await;
        }
        let inserted = github_deliveries::ActiveModel {
            id: Set(id.to_owned()),
            event: Set(event.to_owned()),
            payload: Set(payload.to_owned()),
            status: Set("pending".into()),
            attempts: Set(0),
            received_at: Set(Utc::now()),
            processed_at: Set(None),
            error: Set(None),
            next_attempt_at: Set(None),
        }
        .insert(&self.db)
        .await;
        match inserted {
            Ok(_) => Ok(DeliveryClaim::Fresh),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                match github_deliveries::Entity::find_by_id(id.to_owned())
                    .one(&self.db)
                    .await?
                {
                    Some(existing) => self.claim_existing_delivery(existing).await,
                    None => Err(e.into()),
                }
            }
            Err(e) => Err(e.into()),
        }
    }

    async fn claim_existing_delivery(
        &self,
        existing: github_deliveries::Model,
    ) -> Result<DeliveryClaim, Error> {
        if existing.status == "done" {
            return Ok(DeliveryClaim::Duplicate);
        }
        if existing.status == "exhausted" {
            let mut active: github_deliveries::ActiveModel = existing.into();
            active.status = Set("pending".into());
            active.attempts = Set(0);
            active.processed_at = Set(None);
            active.next_attempt_at = Set(None);
            active.update(&self.db).await?;
        }
        Ok(DeliveryClaim::Retry)
    }

    /// Deliveries still waiting to be handled, oldest first.
    pub async fn pending_github_deliveries(
        &self,
        limit: u64,
    ) -> Result<Vec<GithubDelivery>, Error> {
        Ok(github_deliveries::Entity::find()
            .filter(github_deliveries::Column::Status.is_in(["pending", "failed"]))
            .filter(
                github_deliveries::Column::NextAttemptAt
                    .is_null()
                    .or(github_deliveries::Column::NextAttemptAt.lte(Utc::now())),
            )
            .order_by_asc(github_deliveries::Column::ReceivedAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(delivery)
            .collect())
    }

    /// Takes due deliveries for this worker. Each row moves to `processing` in the same
    /// write, so a second worker listing at the same time gets none of them. A row left
    /// `processing` longer than `stale_after` (the worker died) is due again.
    pub async fn claim_due_github_deliveries(
        &self,
        limit: u64,
        stale_after: Duration,
    ) -> Result<Vec<GithubDelivery>, Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        github_deliveries::Entity::update_many()
            .col_expr(github_deliveries::Column::Status, Expr::value("pending"))
            .filter(github_deliveries::Column::Status.eq("processing"))
            .filter(github_deliveries::Column::ProcessedAt.lt(now - stale_after))
            .exec(&txn)
            .await?;
        let due = github_deliveries::Entity::find()
            .filter(github_deliveries::Column::Status.is_in(["pending", "failed"]))
            .filter(
                github_deliveries::Column::NextAttemptAt
                    .is_null()
                    .or(github_deliveries::Column::NextAttemptAt.lte(now)),
            )
            .order_by_asc(github_deliveries::Column::ReceivedAt)
            .limit(limit)
            .all(&txn)
            .await?;
        let mut claimed = Vec::new();
        for row in due {
            let attempts = row.attempts + 1;
            let n = github_deliveries::Entity::update_many()
                .col_expr(github_deliveries::Column::Status, Expr::value("processing"))
                .col_expr(github_deliveries::Column::ProcessedAt, Expr::value(now))
                .col_expr(github_deliveries::Column::Attempts, Expr::value(attempts))
                .filter(github_deliveries::Column::Id.eq(row.id.as_str()))
                .filter(github_deliveries::Column::Status.is_in(["pending", "failed"]))
                .exec(&txn)
                .await?
                .rows_affected;
            if n == 1 {
                let mut taken = delivery(row);
                taken.status = "processing".into();
                taken.processed_at = Some(now);
                taken.attempts = attempts;
                claimed.push(taken);
            }
        }
        txn.commit().await?;
        Ok(claimed)
    }

    /// A delivery by id.
    pub async fn github_delivery(&self, id: &str) -> Result<Option<GithubDelivery>, Error> {
        Ok(github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(delivery))
    }

    /// Marks a delivery handled (`done`), failed so it can be retried, or `exhausted`
    /// after the attempt limit. Exhausted deliveries stay recoverable by redelivery.
    pub async fn finish_github_delivery(
        &self,
        id: &str,
        status: &str,
        attempts: i32,
    ) -> Result<(), Error> {
        self.finish_github_delivery_with(id, status, attempts, None, None)
            .await
    }

    /// Like [`Self::finish_github_delivery`], and records why it failed and when to try again.
    pub async fn finish_github_delivery_with(
        &self,
        id: &str,
        status: &str,
        attempts: i32,
        error: Option<&str>,
        next_attempt_at: Option<DateTime<Utc>>,
    ) -> Result<(), Error> {
        if let Some(row) = github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        {
            let mut active: github_deliveries::ActiveModel = row.into();
            active.status = Set(status.to_owned());
            active.attempts = Set(attempts);
            active.processed_at = Set(Some(Utc::now()));
            active.error = Set(error.map(str::to_owned));
            active.next_attempt_at = Set(next_attempt_at);
            active.update(&self.db).await?;
        }
        Ok(())
    }

    /// Exhausted deliveries whose payload names this GitHub repository, newest first.
    pub async fn exhausted_github_deliveries(
        &self,
        owner: &str,
        name: &str,
    ) -> Result<Vec<GithubDelivery>, Error> {
        let owner = owner.to_ascii_lowercase();
        let name = name.to_ascii_lowercase();
        let mut found = Vec::new();
        let mut offset = 0;
        loop {
            let rows = github_deliveries::Entity::find()
                .filter(github_deliveries::Column::Status.eq("exhausted"))
                .filter(github_deliveries::Column::Event.is_in(["push", "pull_request"]))
                .order_by_desc(github_deliveries::Column::ReceivedAt)
                .offset(offset)
                .limit(50)
                .all(&self.db)
                .await?;
            if rows.is_empty() {
                break;
            }
            offset += rows.len() as u64;
            for row in rows {
                let d = delivery(row);
                if payload_repo(&d.payload).is_some_and(|(o, n)| o == owner && n == name) {
                    found.push(d);
                    if found.len() == 50 {
                        return Ok(found);
                    }
                }
            }
        }
        Ok(found)
    }

    /// Puts an exhausted delivery back in the queue.
    pub async fn retry_github_delivery(&self, id: &str) -> Result<bool, Error> {
        let Some(row) = github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        else {
            return Ok(false);
        };
        if row.status != "exhausted" {
            return Ok(false);
        }
        let updated = github_deliveries::Entity::update_many()
            .col_expr(
                github_deliveries::Column::Status,
                sea_orm::sea_query::Expr::value("pending"),
            )
            .col_expr(
                github_deliveries::Column::Attempts,
                sea_orm::sea_query::Expr::value(0),
            )
            .col_expr(
                github_deliveries::Column::ProcessedAt,
                sea_orm::sea_query::Expr::value(Option::<chrono::DateTime<Utc>>::None),
            )
            .col_expr(
                github_deliveries::Column::NextAttemptAt,
                sea_orm::sea_query::Expr::value(Option::<chrono::DateTime<Utc>>::None),
            )
            .filter(github_deliveries::Column::Id.eq(id))
            .filter(github_deliveries::Column::Status.eq("exhausted"))
            .exec(&self.db)
            .await?;
        Ok(updated.rows_affected == 1)
    }

    /// Records or updates the GitHub Check Run for a Lorx run. The GitHub repository
    /// identity is stored on insert and kept on later updates.
    pub async fn put_github_check_run(
        &self,
        new: NewGithubCheckRun<'_>,
    ) -> Result<GithubCheckRun, Error> {
        let now = Utc::now();
        if let Some(existing) = github_check_runs::Entity::find_by_id(new.run_id.to_owned())
            .one(&self.db)
            .await?
        {
            let mut active: github_check_runs::ActiveModel = existing.into();
            active.check_run_id = Set(new.check_run_id);
            active.head_sha = Set(new.head_sha.to_owned());
            active.name = Set(new.name.to_owned());
            active.status = Set(new.status.to_owned());
            active.conclusion = Set(new.conclusion.map(str::to_owned));
            active.updated_at = Set(now);
            return Ok(check_run(active.update(&self.db).await?));
        }
        let inserted = github_check_runs::ActiveModel {
            run_id: Set(new.run_id.to_owned()),
            check_run_id: Set(new.check_run_id),
            github_owner: Set(new.github_owner.to_owned()),
            github_name: Set(new.github_name.to_owned()),
            installation_id: Set(new.installation_id),
            head_sha: Set(new.head_sha.to_owned()),
            name: Set(new.name.to_owned()),
            status: Set(new.status.to_owned()),
            conclusion: Set(new.conclusion.map(str::to_owned)),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await?;
        Ok(check_run(inserted))
    }

    /// The GitHub Check Run stored for a Lorx run, if any.
    pub async fn github_check_run(&self, run_id: &str) -> Result<Option<GithubCheckRun>, Error> {
        Ok(github_check_runs::Entity::find_by_id(run_id.to_owned())
            .one(&self.db)
            .await?
            .map(check_run))
    }

    /// The stored Check Run GitHub knows by this id, if Lorx created it.
    pub async fn github_check_by_github_id(
        &self,
        check_run_id: i64,
    ) -> Result<Option<GithubCheckRun>, Error> {
        Ok(github_check_runs::Entity::find()
            .filter(github_check_runs::Column::CheckRunId.eq(check_run_id))
            .one(&self.db)
            .await?
            .map(check_run))
    }

    /// Check Runs GitHub still shows as unfinished in an installation, newest first.
    pub async fn unfinished_github_checks(
        &self,
        installation_id: i64,
        limit: u64,
    ) -> Result<Vec<GithubCheckRun>, Error> {
        Ok(github_check_runs::Entity::find()
            .filter(github_check_runs::Column::InstallationId.eq(installation_id))
            .filter(github_check_runs::Column::Status.ne("completed"))
            .order_by_desc(github_check_runs::Column::UpdatedAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(check_run)
            .collect())
    }

    /// Drops the stored Check Run for a run. The next sync recovers the GitHub check by
    /// `external_id` instead of creating a second one.
    pub async fn delete_github_check_run(&self, run_id: &str) -> Result<bool, Error> {
        let n = github_check_runs::Entity::delete_by_id(run_id.to_owned())
            .exec(&self.db)
            .await?
            .rows_affected;
        Ok(n > 0)
    }

    /// The stored comment row for a GitHub pull request, if Lorx has claimed one.
    pub async fn github_pr_comment(
        &self,
        owner: &str,
        name: &str,
        pull_number: i64,
    ) -> Result<Option<GithubPrComment>, Error> {
        let Some(owner_key) = ascii_key(owner) else {
            return Ok(None);
        };
        let Some(name_key) = ascii_key(name) else {
            return Ok(None);
        };
        Ok(github_pr_comments::Entity::find()
            .filter(github_pr_comments::Column::GithubOwnerKey.eq(owner_key))
            .filter(github_pr_comments::Column::GithubNameKey.eq(name_key))
            .filter(github_pr_comments::Column::PullNumber.eq(pull_number))
            .one(&self.db)
            .await?
            .map(pr_comment))
    }

    /// Claims the one comment row for this pull request. The first caller inserts it;
    /// later callers get the existing row, so two updates cannot each decide to create.
    pub async fn claim_github_pr_comment(
        &self,
        owner: &str,
        name: &str,
        pull_number: i64,
        installation_id: i64,
        head_sha: &str,
    ) -> Result<GithubPrComment, Error> {
        let owner_key = ascii_key(owner).ok_or(Error::GithubRepoTaken)?;
        let name_key = ascii_key(name).ok_or(Error::GithubRepoTaken)?;
        if let Some(existing) = self.github_pr_comment(owner, name, pull_number).await? {
            return Ok(existing);
        }
        let now = Utc::now();
        let inserted = github_pr_comments::ActiveModel {
            id: Set(new_id()),
            github_owner: Set(owner.to_owned()),
            github_name: Set(name.to_owned()),
            github_owner_key: Set(owner_key),
            github_name_key: Set(name_key),
            pull_number: Set(pull_number),
            installation_id: Set(installation_id),
            comment_id: Set(None),
            head_sha: Set(head_sha.to_owned()),
            body: Set(None),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await;
        match inserted {
            Ok(row) => Ok(pr_comment(row)),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => self
                .github_pr_comment(owner, name, pull_number)
                .await?
                .ok_or(Error::GithubRepoTaken),
            Err(e) => Err(e.into()),
        }
    }

    /// Records GitHub's comment id and the commit the comment now describes.
    pub async fn set_github_pr_comment(
        &self,
        owner: &str,
        name: &str,
        pull_number: i64,
        comment_id: i64,
        head_sha: &str,
        body: &str,
    ) -> Result<(), Error> {
        let Some(owner_key) = ascii_key(owner) else {
            return Ok(());
        };
        let Some(name_key) = ascii_key(name) else {
            return Ok(());
        };
        github_pr_comments::Entity::update_many()
            .col_expr(
                github_pr_comments::Column::CommentId,
                Expr::value(Some(comment_id)),
            )
            .col_expr(
                github_pr_comments::Column::HeadSha,
                Expr::value(head_sha.to_owned()),
            )
            .col_expr(
                github_pr_comments::Column::Body,
                Expr::value(Some(body.to_owned())),
            )
            .col_expr(
                github_pr_comments::Column::UpdatedAt,
                Expr::value(Utc::now()),
            )
            .filter(github_pr_comments::Column::GithubOwnerKey.eq(owner_key))
            .filter(github_pr_comments::Column::GithubNameKey.eq(name_key))
            .filter(github_pr_comments::Column::PullNumber.eq(pull_number))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Forgets a stored GitHub comment id after GitHub says that comment is gone.
    pub async fn clear_github_pr_comment_id(
        &self,
        owner: &str,
        name: &str,
        pull_number: i64,
    ) -> Result<(), Error> {
        let Some(owner_key) = ascii_key(owner) else {
            return Ok(());
        };
        let Some(name_key) = ascii_key(name) else {
            return Ok(());
        };
        github_pr_comments::Entity::update_many()
            .col_expr(
                github_pr_comments::Column::CommentId,
                Expr::value(Option::<i64>::None),
            )
            .col_expr(
                github_pr_comments::Column::Body,
                Expr::value(Option::<String>::None),
            )
            .filter(github_pr_comments::Column::GithubOwnerKey.eq(owner_key))
            .filter(github_pr_comments::Column::GithubNameKey.eq(name_key))
            .filter(github_pr_comments::Column::PullNumber.eq(pull_number))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Drops stored pull request comments for a GitHub repository.
    pub async fn delete_github_pr_comments(&self, owner: &str, name: &str) -> Result<(), Error> {
        let Some(owner_key) = ascii_key(owner) else {
            return Ok(());
        };
        let Some(name_key) = ascii_key(name) else {
            return Ok(());
        };
        github_pr_comments::Entity::delete_many()
            .filter(github_pr_comments::Column::GithubOwnerKey.eq(owner_key))
            .filter(github_pr_comments::Column::GithubNameKey.eq(name_key))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Records an external check. A later event that would rewind a finished check to queued
    /// is ignored, so out-of-order deliveries do not duplicate or undo a result.
    pub async fn put_github_external_check(
        &self,
        new: NewGithubExternalCheck<'_>,
    ) -> Result<GithubExternalCheck, Error> {
        let now = Utc::now();
        if let Some(existing) = github_external_checks::Entity::find()
            .filter(github_external_checks::Column::RepoId.eq(new.repo_id))
            .filter(github_external_checks::Column::Kind.eq(new.kind))
            .filter(github_external_checks::Column::ExternalId.eq(new.external_id))
            .one(&self.db)
            .await?
        {
            if status_rank(new.status) < status_rank(&existing.status) {
                return Ok(external_check(existing));
            }
            let mut active: github_external_checks::ActiveModel = existing.into();
            active.head_sha = Set(new.head_sha.to_owned());
            active.name = Set(new.name.to_owned());
            active.provider = Set(new.provider.to_owned());
            active.status = Set(new.status.to_owned());
            active.conclusion = Set(new.conclusion.map(str::to_owned));
            active.details_url = Set(new.details_url.map(str::to_owned));
            active.html_url = Set(new.html_url.map(str::to_owned));
            active.description = Set(new.description.map(str::to_owned));
            active.updated_at = Set(now);
            return Ok(external_check(active.update(&self.db).await?));
        }
        let inserted = github_external_checks::ActiveModel {
            id: Set(new_id()),
            repo_id: Set(new.repo_id.to_owned()),
            head_sha: Set(new.head_sha.to_owned()),
            kind: Set(new.kind.to_owned()),
            external_id: Set(new.external_id),
            name: Set(new.name.to_owned()),
            provider: Set(new.provider.to_owned()),
            status: Set(new.status.to_owned()),
            conclusion: Set(new.conclusion.map(str::to_owned)),
            details_url: Set(new.details_url.map(str::to_owned)),
            html_url: Set(new.html_url.map(str::to_owned)),
            description: Set(new.description.map(str::to_owned)),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await?;
        Ok(external_check(inserted))
    }

    /// External checks on one commit, oldest first.
    pub async fn github_external_checks(
        &self,
        repo_id: &str,
        head_sha: &str,
    ) -> Result<Vec<GithubExternalCheck>, Error> {
        Ok(github_external_checks::Entity::find()
            .filter(github_external_checks::Column::RepoId.eq(repo_id))
            .filter(github_external_checks::Column::HeadSha.eq(head_sha))
            .order_by_asc(github_external_checks::Column::Name)
            .all(&self.db)
            .await?
            .into_iter()
            .map(external_check)
            .collect())
    }

    /// Records a deployment. A finished deployment is not rewound by a stale earlier status.
    pub async fn put_github_deployment(
        &self,
        new: NewGithubDeployment<'_>,
    ) -> Result<GithubDeployment, Error> {
        let now = Utc::now();
        if let Some(existing) = github_deployments::Entity::find()
            .filter(github_deployments::Column::RepoId.eq(new.repo_id))
            .filter(github_deployments::Column::DeploymentId.eq(new.deployment_id))
            .one(&self.db)
            .await?
        {
            if status_rank(new.status) < status_rank(&existing.status) {
                return Ok(deployment(existing));
            }
            let mut active: github_deployments::ActiveModel = existing.into();
            active.head_sha = Set(new.head_sha.to_owned());
            active.environment = Set(new.environment.to_owned());
            active.provider = Set(new.provider.to_owned());
            active.status = Set(new.status.to_owned());
            active.environment_url = Set(new.environment_url.map(str::to_owned));
            active.log_url = Set(new.log_url.map(str::to_owned));
            active.updated_at = Set(now);
            return Ok(deployment(active.update(&self.db).await?));
        }
        let inserted = github_deployments::ActiveModel {
            id: Set(new_id()),
            repo_id: Set(new.repo_id.to_owned()),
            head_sha: Set(new.head_sha.to_owned()),
            deployment_id: Set(new.deployment_id),
            environment: Set(new.environment.to_owned()),
            provider: Set(new.provider.to_owned()),
            status: Set(new.status.to_owned()),
            environment_url: Set(new.environment_url.map(str::to_owned)),
            log_url: Set(new.log_url.map(str::to_owned)),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await?;
        Ok(deployment(inserted))
    }

    /// Deployments of one commit.
    pub async fn github_deployments(
        &self,
        repo_id: &str,
        head_sha: &str,
    ) -> Result<Vec<GithubDeployment>, Error> {
        Ok(github_deployments::Entity::find()
            .filter(github_deployments::Column::RepoId.eq(repo_id))
            .filter(github_deployments::Column::HeadSha.eq(head_sha))
            .order_by_asc(github_deployments::Column::Environment)
            .all(&self.db)
            .await?
            .into_iter()
            .map(deployment)
            .collect())
    }

    /// Records the title, body and branch of a GitHub pull request.
    pub async fn put_github_pull(&self, new: NewGithubPull<'_>) -> Result<GithubPull, Error> {
        let now = Utc::now();
        if let Some(existing) = github_pulls::Entity::find()
            .filter(github_pulls::Column::RepoId.eq(new.repo_id))
            .filter(github_pulls::Column::Number.eq(new.number))
            .one(&self.db)
            .await?
        {
            let mut active: github_pulls::ActiveModel = existing.into();
            active.title = Set(new.title.to_owned());
            active.body = Set(new.body.to_owned());
            active.head_ref = Set(new.head_ref.to_owned());
            active.head_sha = Set(new.head_sha.to_owned());
            active.updated_at = Set(now);
            return Ok(pull(active.update(&self.db).await?));
        }
        let inserted = github_pulls::ActiveModel {
            id: Set(new_id()),
            repo_id: Set(new.repo_id.to_owned()),
            number: Set(new.number),
            title: Set(new.title.to_owned()),
            body: Set(new.body.to_owned()),
            head_ref: Set(new.head_ref.to_owned()),
            head_sha: Set(new.head_sha.to_owned()),
            updated_at: Set(now),
        }
        .insert(&self.db)
        .await?;
        Ok(pull(inserted))
    }

    /// A stored GitHub pull request, if one was seen.
    pub async fn github_pull(
        &self,
        repo_id: &str,
        number: i64,
    ) -> Result<Option<GithubPull>, Error> {
        Ok(github_pulls::Entity::find()
            .filter(github_pulls::Column::RepoId.eq(repo_id))
            .filter(github_pulls::Column::Number.eq(number))
            .one(&self.db)
            .await?
            .map(pull))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    async fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        let store = Store::connect(&url).await.unwrap();
        store.migrate().await.unwrap();
        (dir, store)
    }

    async fn seed_repo(store: &Store, repo_id: &str, name: &str) {
        use crate::entity::users;
        use sea_orm::{ActiveModelTrait, Set};
        let owner_id = format!("01USER{}", &repo_id[6..]);
        let now = Utc::now();
        users::ActiveModel {
            id: Set(owner_id.clone()),
            username: Set(name.to_owned()),
            username_key: Set(name.to_ascii_lowercase()),
            name: Set(name.to_owned()),
            kind: Set("personal".into()),
            pending_team_name: Set(None),
            plan: Set("free".into()),
            security_stamp: Set("stamp".into()),
            created_at: Set(now),
            verified_at: Set(Some(now)),
            disabled_at: Set(None),
        }
        .insert(&store.db)
        .await
        .unwrap();
        store
            .create_repo(crate::NewRepo {
                id: repo_id,
                owner_id: &owner_id,
                name,
                description: "",
                visibility: lorx_core::Visibility::Private,
                default_branch: "main",
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn linking_a_github_repo_is_unique_per_lorx_and_github_repo() {
        let (_dir, store) = store().await;
        let repo_a = "01AAAAAAAAAAAAAAAAAAAAAAAA";
        let repo_b = "01BBBBBBBBBBBBBBBBBBBBBBBB";
        seed_repo(&store, repo_a, "appa").await;
        seed_repo(&store, repo_b, "appb").await;
        let a = store
            .put_github_link(NewGithubRepoLink {
                repo_id: repo_a,
                github_owner: "Acme",
                github_name: "App",
                installation_id: 9,
                enabled: true,
            })
            .await
            .unwrap();
        assert_eq!(a.github_owner, "Acme");
        let found = store
            .github_link_by_github("acme", "app")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.repo_id, repo_a);
        let err = store
            .put_github_link(NewGithubRepoLink {
                repo_id: repo_b,
                github_owner: "acme",
                github_name: "app",
                installation_id: 9,
                enabled: true,
            })
            .await
            .unwrap_err();
        assert!(matches!(err, Error::GithubRepoTaken));
        store
            .put_github_link(NewGithubRepoLink {
                repo_id: repo_a,
                github_owner: "acme",
                github_name: "other",
                installation_id: 11,
                enabled: false,
            })
            .await
            .unwrap();
        let updated = store.github_link_by_repo(repo_a).await.unwrap().unwrap();
        assert_eq!(updated.github_name, "other");
        assert!(!updated.enabled);
        assert!(store.delete_github_link(repo_a).await.unwrap());
        assert!(store.github_link_by_repo(repo_a).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn purging_a_repository_releases_its_github_link() {
        let (_dir, store) = store().await;
        let repo_id = "01CCCCCCCCCCCCCCCCCCCCCCCC";
        seed_repo(&store, repo_id, "purge").await;
        store
            .put_github_link(NewGithubRepoLink {
                repo_id,
                github_owner: "acme",
                github_name: "app",
                installation_id: 9,
                enabled: true,
            })
            .await
            .unwrap();
        store
            .soft_delete_repo(repo_id, chrono::Duration::seconds(0))
            .await
            .unwrap();
        assert!(
            store.github_link_by_repo(repo_id).await.unwrap().is_some(),
            "soft delete keeps the GitHub link so a restore still has it"
        );
        let run = store
            .create_run(crate::NewRun {
                repo_id: repo_id.to_owned(),
                workflow: "ci".into(),
                trigger: "github".into(),
                trigger_detail: "{}".into(),
                actor_id: None,
                commit_sha: "b".repeat(40),
                branch: Some("main".into()),
                problems: "[]".into(),
                keep_going: false,
                jobs: vec![],
            })
            .await
            .unwrap();
        store
            .put_github_check_run(NewGithubCheckRun {
                run_id: &run.id,
                check_run_id: 7,
                github_owner: "acme",
                github_name: "app",
                installation_id: 9,
                head_sha: &run.commit_sha,
                name: "Lorx / ci",
                status: "queued",
                conclusion: None,
            })
            .await
            .unwrap();
        assert!(
            store
                .claim_repo_purge(repo_id, Utc::now() + chrono::Duration::seconds(1))
                .await
                .unwrap()
        );
        assert!(store.github_link_by_repo(repo_id).await.unwrap().is_none());
        assert!(
            store
                .github_link_by_github("acme", "app")
                .await
                .unwrap()
                .is_none()
        );
        assert!(store.github_check_run(&run.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn purging_a_repository_drops_its_pull_request_comment_rows() {
        let (_dir, store) = store().await;
        let repo_id = "01DDDDDDDDDDDDDDDDDDDDDDDD";
        seed_repo(&store, repo_id, "purgec").await;
        store
            .put_github_link(NewGithubRepoLink {
                repo_id,
                github_owner: "acme",
                github_name: "app",
                installation_id: 9,
                enabled: true,
            })
            .await
            .unwrap();
        store
            .claim_github_pr_comment("Acme", "App", 4, 9, "eee")
            .await
            .unwrap();
        store
            .soft_delete_repo(repo_id, chrono::Duration::seconds(0))
            .await
            .unwrap();
        assert!(
            store
                .claim_repo_purge(repo_id, Utc::now() + chrono::Duration::seconds(1))
                .await
                .unwrap()
        );
        assert!(
            store
                .github_pr_comment("acme", "app", 4)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn deliveries_are_claimed_once_and_retried_until_done() {
        let (_dir, store) = store().await;
        assert_eq!(
            store
                .claim_github_delivery("d1", "push", "{}")
                .await
                .unwrap(),
            DeliveryClaim::Fresh
        );
        assert_eq!(
            store
                .claim_github_delivery("d1", "push", "{}")
                .await
                .unwrap(),
            DeliveryClaim::Retry
        );
        store.finish_github_delivery("d1", "done", 1).await.unwrap();
        assert_eq!(
            store
                .claim_github_delivery("d1", "push", "{}")
                .await
                .unwrap(),
            DeliveryClaim::Duplicate
        );
        store
            .claim_github_delivery("d2", "ping", "{}")
            .await
            .unwrap();
        store
            .finish_github_delivery("d2", "failed", 1)
            .await
            .unwrap();
        let pending = store.pending_github_deliveries(10).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "d2");
        store
            .finish_github_delivery("d2", "exhausted", 5)
            .await
            .unwrap();
        assert!(
            store
                .pending_github_deliveries(10)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .claim_github_delivery("d2", "ping", "{}")
                .await
                .unwrap(),
            DeliveryClaim::Retry
        );
        let pending = store.pending_github_deliveries(10).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].attempts, 0);
    }

    /// Two delivery workers that both list due rows see the same delivery, so both can
    /// start CI for it. Claiming must give each due delivery to one worker.
    #[tokio::test]
    async fn two_workers_do_not_take_the_same_due_delivery() {
        let (_dir, store) = store().await;
        store
            .claim_github_delivery("race-1", "push", "{}")
            .await
            .unwrap();
        let a = store.clone();
        let b = store.clone();
        let stale = Duration::minutes(30);
        let (left, right) = tokio::join!(
            a.claim_due_github_deliveries(10, stale),
            b.claim_due_github_deliveries(10, stale)
        );
        let left = left.unwrap();
        let right = right.unwrap();
        let taken = left.len() + right.len();
        assert_eq!(
            taken, 1,
            "both workers claimed the same due delivery: left={left:?} right={right:?}"
        );
        let held = store.github_delivery("race-1").await.unwrap().unwrap();
        assert_eq!(held.status, "processing");
        assert_eq!(held.attempts, 1);
        assert!(
            store
                .pending_github_deliveries(10)
                .await
                .unwrap()
                .is_empty(),
            "a claimed delivery is still listed as due"
        );
    }

    #[tokio::test]
    async fn a_stale_processing_delivery_is_due_again() {
        let (_dir, store) = store().await;
        store
            .claim_github_delivery("stale-1", "push", "{}")
            .await
            .unwrap();
        let claimed = store
            .claim_due_github_deliveries(10, Duration::minutes(30))
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].attempts, 1);
        // Still held: a second claim gets nothing.
        assert!(
            store
                .claim_due_github_deliveries(10, Duration::minutes(30))
                .await
                .unwrap()
                .is_empty()
        );
        // Held longer than the stale window: due again.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let again = store
            .claim_due_github_deliveries(10, Duration::zero())
            .await
            .unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].id, "stale-1");
        assert_eq!(again[0].attempts, 2);
    }

    #[tokio::test]
    async fn check_run_names_can_hold_the_lorx_prefix() {
        let (_dir, store) = store().await;
        let repo_id = "01DDDDDDDDDDDDDDDDDDDDDDDD";
        seed_repo(&store, repo_id, "checks").await;
        let run = store
            .create_run(crate::NewRun {
                repo_id: repo_id.to_owned(),
                workflow: "w".repeat(200),
                trigger: "github".into(),
                trigger_detail: "{}".into(),
                actor_id: None,
                commit_sha: "a".repeat(40),
                branch: Some("main".into()),
                problems: "[]".into(),
                keep_going: false,
                jobs: vec![],
            })
            .await
            .unwrap();
        let name = format!("Lorx / {}", "w".repeat(200));
        assert!(name.len() > 200);
        let stored = store
            .put_github_check_run(NewGithubCheckRun {
                run_id: &run.id,
                check_run_id: 42,
                github_owner: "acme",
                github_name: "app",
                installation_id: 9,
                head_sha: &run.commit_sha,
                name: &name,
                status: "queued",
                conclusion: None,
            })
            .await
            .unwrap();
        assert_eq!(stored.name, name);
        assert_eq!(stored.github_owner, "acme");
    }

    #[tokio::test]
    async fn one_comment_row_is_claimed_per_pull_request() {
        let (_dir, store) = store().await;
        let first = store
            .claim_github_pr_comment("Acme", "App", 7, 9, "aaa")
            .await
            .unwrap();
        let second = store
            .claim_github_pr_comment("acme", "app", 7, 9, "bbb")
            .await
            .unwrap();
        assert_eq!(first.id, second.id);
        store
            .set_github_pr_comment("acme", "app", 7, 42, "bbb", "body")
            .await
            .unwrap();
        let stored = store
            .github_pr_comment("ACME", "APP", 7)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.comment_id, Some(42));
        assert_eq!(stored.head_sha, "bbb");
        let other = store
            .claim_github_pr_comment("acme", "app", 8, 9, "ccc")
            .await
            .unwrap();
        assert_ne!(other.id, first.id);
    }

    #[tokio::test]
    async fn external_checks_upsert_and_ignore_a_stale_rewind() {
        let (_dir, store) = store().await;
        let repo_id = "01EEEEEEEEEEEEEEEEEEEEEEEE";
        seed_repo(&store, repo_id, "ext").await;
        let sha = "c".repeat(40);
        store
            .put_github_external_check(NewGithubExternalCheck {
                repo_id,
                head_sha: &sha,
                kind: "check_run",
                external_id: 501,
                name: "Cloudflare Pages",
                provider: "Cloudflare Pages",
                status: "in_progress",
                conclusion: None,
                details_url: Some("https://dash.cloudflare.example/pages/app"),
                html_url: None,
                description: None,
            })
            .await
            .unwrap();
        store
            .put_github_external_check(NewGithubExternalCheck {
                repo_id,
                head_sha: &sha,
                kind: "check_run",
                external_id: 501,
                name: "Cloudflare Pages",
                provider: "Cloudflare Pages",
                status: "completed",
                conclusion: Some("success"),
                details_url: Some("https://dash.cloudflare.example/pages/app"),
                html_url: None,
                description: None,
            })
            .await
            .unwrap();
        let stale = store
            .put_github_external_check(NewGithubExternalCheck {
                repo_id,
                head_sha: &sha,
                kind: "check_run",
                external_id: 501,
                name: "Cloudflare Pages",
                provider: "Cloudflare Pages",
                status: "queued",
                conclusion: None,
                details_url: None,
                html_url: None,
                description: None,
            })
            .await
            .unwrap();
        assert_eq!(stale.status, "completed");
        assert_eq!(stale.conclusion.as_deref(), Some("success"));
        let listed = store.github_external_checks(repo_id, &sha).await.unwrap();
        assert_eq!(listed.len(), 1);
    }
}
