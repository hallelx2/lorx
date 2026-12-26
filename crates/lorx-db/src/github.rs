//! GitHub App CI bridge: repository links, webhook deliveries and Check Run ids.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set, SqlErr,
};

use crate::{
    Error, Store,
    entity::{github_check_runs, github_deliveries, github_repo_links},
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
}

/// Whether claiming a delivery id is the first time it was seen, a retry of unfinished
/// work, or a duplicate of one already handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryClaim {
    Fresh,
    Retry,
    Duplicate,
}

/// The GitHub Check Run recorded for a Lorx run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubCheckRun {
    pub run_id: String,
    pub check_run_id: i64,
    pub head_sha: String,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub updated_at: DateTime<Utc>,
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
    }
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
    }
}

fn check_run(m: github_check_runs::Model) -> GithubCheckRun {
    GithubCheckRun {
        run_id: m.run_id,
        check_run_id: m.check_run_id,
        head_sha: m.head_sha,
        name: m.name,
        status: m.status,
        conclusion: m.conclusion,
        updated_at: m.updated_at,
    }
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
        let now = Utc::now();
        if let Some(existing) = github_repo_links::Entity::find()
            .filter(github_repo_links::Column::RepoId.eq(new.repo_id))
            .one(&self.db)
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
            let updated = active
                .update(&self.db)
                .await
                .map_err(|e| match e.sql_err() {
                    Some(SqlErr::UniqueConstraintViolation(_)) => Error::GithubRepoTaken,
                    _ => e.into(),
                })?;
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
        }
        .insert(&self.db)
        .await
        .map_err(|e| match e.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => Error::GithubRepoTaken,
            _ => e.into(),
        })?;
        Ok(link(inserted))
    }

    /// The GitHub link for a Lorx repository, if any.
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

    /// Records a webhook delivery. A delivery already marked `done` is a duplicate; one
    /// still `pending` or `failed` is a retry.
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
            return Ok(if existing.status == "done" {
                DeliveryClaim::Duplicate
            } else {
                DeliveryClaim::Retry
            });
        }
        let inserted = github_deliveries::ActiveModel {
            id: Set(id.to_owned()),
            event: Set(event.to_owned()),
            payload: Set(payload.to_owned()),
            status: Set("pending".into()),
            attempts: Set(0),
            received_at: Set(Utc::now()),
            processed_at: Set(None),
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
                    Some(existing) if existing.status == "done" => Ok(DeliveryClaim::Duplicate),
                    Some(_) => Ok(DeliveryClaim::Retry),
                    None => Err(e.into()),
                }
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Deliveries still waiting to be handled, oldest first.
    pub async fn pending_github_deliveries(
        &self,
        limit: u64,
    ) -> Result<Vec<GithubDelivery>, Error> {
        Ok(github_deliveries::Entity::find()
            .filter(github_deliveries::Column::Status.is_in(["pending", "failed"]))
            .order_by_asc(github_deliveries::Column::ReceivedAt)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(delivery)
            .collect())
    }

    /// A delivery by id.
    pub async fn github_delivery(&self, id: &str) -> Result<Option<GithubDelivery>, Error> {
        Ok(github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(delivery))
    }

    /// Marks a delivery handled, or failed so it can be retried.
    pub async fn finish_github_delivery(
        &self,
        id: &str,
        ok: bool,
        attempts: i32,
    ) -> Result<(), Error> {
        if let Some(row) = github_deliveries::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        {
            let mut active: github_deliveries::ActiveModel = row.into();
            active.status = Set(if ok { "done" } else { "failed" }.into());
            active.attempts = Set(attempts);
            active.processed_at = Set(Some(Utc::now()));
            active.update(&self.db).await?;
        }
        Ok(())
    }

    /// Records or updates the GitHub Check Run for a Lorx run.
    pub async fn put_github_check_run(
        &self,
        run_id: &str,
        check_run_id: i64,
        head_sha: &str,
        name: &str,
        status: &str,
        conclusion: Option<&str>,
    ) -> Result<GithubCheckRun, Error> {
        let now = Utc::now();
        if let Some(existing) = github_check_runs::Entity::find_by_id(run_id.to_owned())
            .one(&self.db)
            .await?
        {
            let mut active: github_check_runs::ActiveModel = existing.into();
            active.check_run_id = Set(check_run_id);
            active.head_sha = Set(head_sha.to_owned());
            active.name = Set(name.to_owned());
            active.status = Set(status.to_owned());
            active.conclusion = Set(conclusion.map(str::to_owned));
            active.updated_at = Set(now);
            return Ok(check_run(active.update(&self.db).await?));
        }
        let inserted = github_check_runs::ActiveModel {
            run_id: Set(run_id.to_owned()),
            check_run_id: Set(check_run_id),
            head_sha: Set(head_sha.to_owned()),
            name: Set(name.to_owned()),
            status: Set(status.to_owned()),
            conclusion: Set(conclusion.map(str::to_owned)),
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

    #[tokio::test]
    async fn linking_a_github_repo_is_unique_per_lorx_and_github_repo() {
        let (_dir, store) = store().await;
        let repo_a = "01AAAAAAAAAAAAAAAAAAAAAAAA";
        let repo_b = "01BBBBBBBBBBBBBBBBBBBBBBBB";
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
        store.finish_github_delivery("d1", true, 1).await.unwrap();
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
        store.finish_github_delivery("d2", false, 1).await.unwrap();
        let pending = store.pending_github_deliveries(10).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "d2");
    }
}
