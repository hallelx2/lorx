//! Repositories and step-up confirmations.

use chrono::{DateTime, Duration, Utc};
use lorx_core::{Repo, Visibility};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set, SqlErr,
    sea_query::Expr,
};

use crate::{
    Error, Store,
    entity::{repos, step_ups, users},
    new_id,
};

/// Repository names and usernames are ASCII; lookups fold ASCII case only, so no Unicode
/// case-folding (the Kelvin sign, dotless i) gives a repository a second address.
fn ascii_key(s: &str) -> Option<String> {
    s.is_ascii().then(|| s.to_ascii_lowercase())
}

pub struct NewRepo<'a> {
    /// Chosen by the caller, who creates the git directory under this id first.
    pub id: &'a str,
    pub owner_id: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub visibility: Visibility,
    pub default_branch: &'a str,
}

fn repo(m: repos::Model, owner_username: String) -> Repo {
    Repo {
        id: m.id,
        owner_id: m.owner_id,
        owner_username,
        name: m.name,
        description: m.description,
        visibility: Visibility::parse(&m.visibility).unwrap_or(Visibility::Private),
        default_branch: m.default_branch,
        created_at: m.created_at,
        updated_at: m.updated_at,
        deleted_at: m.deleted_at,
        purge_after: m.purge_after,
    }
}

impl Store {
    async fn owner_username(&self, owner_id: &str) -> Result<String, Error> {
        Ok(users::Entity::find_by_id(owner_id.to_owned())
            .one(&self.db)
            .await?
            .map(|u| u.username)
            .unwrap_or_default())
    }

    /// Records a new repository. Fails with [`Error::RepoNameTaken`] when the owner already has
    /// one by that name, in any case, including a soft-deleted one.
    pub async fn create_repo(&self, r: NewRepo<'_>) -> Result<Repo, Error> {
        let now = Utc::now();
        let m = repos::ActiveModel {
            id: Set(r.id.to_owned()),
            owner_id: Set(r.owner_id.to_owned()),
            name: Set(r.name.to_owned()),
            name_key: Set(r.name.to_ascii_lowercase()),
            description: Set(r.description.to_owned()),
            visibility: Set(r.visibility.as_str().to_owned()),
            default_branch: Set(r.default_branch.to_owned()),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            purge_after: Set(None),
        }
        .insert(&self.db)
        .await
        .map_err(|e| match e.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => Error::RepoNameTaken,
            _ => e.into(),
        })?;
        Ok(repo(m, self.owner_username(r.owner_id).await?))
    }

    /// A repository by `owner/name` (ASCII case-insensitive, one optional `.git` suffix), live
    /// or soft-deleted.
    pub async fn repo_by_slug(&self, owner: &str, name: &str) -> Result<Option<Repo>, Error> {
        let name = name.strip_suffix(".git").unwrap_or(name);
        let (Some(owner_key), Some(name_key)) = (ascii_key(owner), ascii_key(name)) else {
            return Ok(None);
        };
        let Some(u) = users::Entity::find()
            .filter(users::Column::UsernameKey.eq(owner_key))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        Ok(repos::Entity::find()
            .filter(repos::Column::OwnerId.eq(u.id.clone()))
            .filter(repos::Column::NameKey.eq(name_key))
            .one(&self.db)
            .await?
            .map(|m| repo(m, u.username)))
    }

    /// Sets a repository public or private. Used when a linked GitHub repository's
    /// visibility is copied onto Lorx.
    pub async fn set_repo_visibility(&self, id: &str, visibility: Visibility) -> Result<(), Error> {
        repos::Entity::update_many()
            .col_expr(repos::Column::Visibility, Expr::value(visibility.as_str()))
            .col_expr(repos::Column::UpdatedAt, Expr::value(Utc::now()))
            .filter(repos::Column::Id.eq(id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    pub async fn repo_by_id(&self, id: &str) -> Result<Option<Repo>, Error> {
        let Some(m) = repos::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let owner = self.owner_username(&m.owner_id).await?;
        Ok(Some(repo(m, owner)))
    }

    /// An owner's live repositories, newest first, `limit` at a time after the `cursor` id.
    /// Private ones only when `include_private`.
    pub async fn repos_of_owner(
        &self,
        owner_id: &str,
        include_private: bool,
        cursor: Option<&str>,
        limit: u64,
    ) -> Result<Vec<Repo>, Error> {
        let mut q = repos::Entity::find()
            .filter(repos::Column::OwnerId.eq(owner_id))
            .filter(repos::Column::DeletedAt.is_null());
        if !include_private {
            q = q.filter(repos::Column::Visibility.eq(Visibility::Public.as_str()));
        }
        if let Some(c) = cursor {
            q = q.filter(repos::Column::Id.lt(c));
        }
        let rows = q
            .order_by_desc(repos::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await?;
        let owner = self.owner_username(owner_id).await?;
        Ok(rows.into_iter().map(|m| repo(m, owner.clone())).collect())
    }

    /// Soft-deletes a live repository, restorable until `purge_after`. False if it was not live.
    pub async fn soft_delete_repo(
        &self,
        id: &str,
        restorable_for: Duration,
    ) -> Result<bool, Error> {
        let now = Utc::now();
        let res = repos::Entity::update_many()
            .col_expr(repos::Column::DeletedAt, Expr::value(now))
            .col_expr(repos::Column::PurgeAfter, Expr::value(now + restorable_for))
            .col_expr(repos::Column::UpdatedAt, Expr::value(now))
            .filter(repos::Column::Id.eq(id))
            .filter(repos::Column::DeletedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Restores a soft-deleted repository that has not been purged. False otherwise.
    pub async fn restore_repo(&self, id: &str) -> Result<bool, Error> {
        let now = Utc::now();
        let res = repos::Entity::update_many()
            .col_expr(
                repos::Column::DeletedAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(
                repos::Column::PurgeAfter,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(repos::Column::UpdatedAt, Expr::value(now))
            .filter(repos::Column::Id.eq(id))
            .filter(repos::Column::DeletedAt.is_not_null())
            .filter(repos::Column::PurgeAfter.gt(now))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Soft-deleted repositories whose restore window ended before `now`.
    pub async fn repos_due_for_purge(&self, now: DateTime<Utc>) -> Result<Vec<Repo>, Error> {
        let rows = repos::Entity::find()
            .filter(repos::Column::DeletedAt.is_not_null())
            .filter(repos::Column::PurgeAfter.lte(now))
            .all(&self.db)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for m in rows {
            let owner = self.owner_username(&m.owner_id).await?;
            out.push(repo(m, owner));
        }
        Ok(out)
    }

    /// Claims a due purge by deleting the row, in one statement: only a repository that is
    /// still deleted and past its restore window goes. The caller removes the git data only
    /// after a successful claim, so a restore that wins the race keeps its data, and a crash in
    /// between leaves an orphaned directory (garbage the sweep removes), never a live
    /// repository without data. True if this call claimed it.
    pub async fn claim_repo_purge(&self, id: &str, now: DateTime<Utc>) -> Result<bool, Error> {
        // The row and its secrets go together (HAL-2342): someone who deleted a repository to
        // be rid of its credentials is rid of them once it is purged, backups after that
        // included. Restoring before then keeps them.
        let txn = self.begin_write().await?;
        let link = crate::entity::github_repo_links::Entity::find()
            .filter(crate::entity::github_repo_links::Column::RepoId.eq(id))
            .one(&txn)
            .await?;
        let res = repos::Entity::delete_many()
            .filter(repos::Column::Id.eq(id))
            .filter(repos::Column::DeletedAt.is_not_null())
            .filter(repos::Column::PurgeAfter.lte(now))
            .exec(&txn)
            .await?;
        let claimed = res.rows_affected == 1;
        if claimed {
            crate::entity::secrets::Entity::delete_many()
                .filter(crate::entity::secrets::Column::Scope.eq("repo"))
                .filter(crate::entity::secrets::Column::OwnerId.eq(id))
                .exec(&txn)
                .await?;
            // And no account secret reaches it any more (HAL-2364).
            crate::entity::secret_repos::Entity::delete_many()
                .filter(crate::entity::secret_repos::Column::RepoId.eq(id))
                .exec(&txn)
                .await?;
            if let Some(link) = link {
                crate::entity::github_pr_comments::Entity::delete_many()
                    .filter(
                        crate::entity::github_pr_comments::Column::GithubOwnerKey
                            .eq(link.github_owner_key),
                    )
                    .filter(
                        crate::entity::github_pr_comments::Column::GithubNameKey
                            .eq(link.github_name_key),
                    )
                    .exec(&txn)
                    .await?;
            }
        }
        txn.commit().await?;
        Ok(claimed)
    }

    // ---- step-up ---------------------------------------------------------------------------

    /// Records that the person at `session_id` just re-authenticated. Returns its id.
    pub async fn create_step_up(
        &self,
        session_id: &str,
        ttl: Duration,
    ) -> Result<(String, DateTime<Utc>), Error> {
        let now = Utc::now();
        let m = step_ups::ActiveModel {
            id: Set(new_id()),
            session_id: Set(session_id.to_owned()),
            created_at: Set(now),
            expires_at: Set(now + ttl),
        }
        .insert(&self.db)
        .await?;
        Ok((m.id, m.expires_at))
    }

    /// Whether `id` is a live step-up made by `session_id`.
    pub async fn step_up_valid(&self, id: &str, session_id: &str) -> Result<bool, Error> {
        Ok(step_ups::Entity::find_by_id(id.to_owned())
            .filter(step_ups::Column::SessionId.eq(session_id))
            .filter(step_ups::Column::ExpiresAt.gt(Utc::now()))
            .one(&self.db)
            .await?
            .is_some())
    }

    pub async fn delete_expired_step_ups(&self) -> Result<u64, Error> {
        Ok(step_ups::Entity::delete_many()
            .filter(step_ups::Column::ExpiresAt.lte(Utc::now()))
            .exec(&self.db)
            .await?
            .rows_affected)
    }
}
