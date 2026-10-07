//! Secrets for actions (HAL-2342): stored sealed, listed by name, never read back by a person.
//! Sealing and opening happen in the server, which holds the key-encryption key; this layer
//! only stores what it is given.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
    sea_query::OnConflict,
};

use crate::{
    entity::{secret_repos, secrets},
    store::{Error, Store},
};

/// Whose a secret is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretScope {
    Repo,
    Account,
}

impl SecretScope {
    pub fn as_str(self) -> &'static str {
        match self {
            SecretScope::Repo => "repo",
            SecretScope::Account => "account",
        }
    }
}

/// A secret as it may be shown: its name and when and by whom it was last set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMeta {
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<String>,
    /// An account secret's reach (HAL-2364): the ids of the repositories it is given to, and no
    /// others. `None` for a repository's own secret.
    pub repositories: Option<Vec<String>>,
}

/// A secret as stored: sealed. Base64 throughout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedSecret {
    pub name: String,
    pub ciphertext: String,
    pub nonce: String,
    pub data_key: String,
    pub kek_id: String,
}

impl Store {
    /// Sets a secret, replacing any of the same name. Whether it was new.
    pub async fn put_secret(
        &self,
        scope: SecretScope,
        owner_id: &str,
        sealed: &SealedSecret,
        by: &str,
    ) -> Result<bool, Error> {
        let now = Utc::now();
        let existed = secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .filter(secrets::Column::Name.eq(sealed.name.as_str()))
            .one(&self.db)
            .await?
            .is_some();
        secrets::Entity::insert(secrets::ActiveModel {
            id: Set(crate::new_id()),
            scope: Set(scope.as_str().to_owned()),
            owner_id: Set(owner_id.to_owned()),
            name: Set(sealed.name.clone()),
            ciphertext: Set(sealed.ciphertext.clone()),
            nonce: Set(sealed.nonce.clone()),
            data_key: Set(sealed.data_key.clone()),
            kek_id: Set(sealed.kek_id.clone()),
            created_at: Set(now),
            updated_at: Set(now),
            updated_by: Set(Some(by.to_owned())),
        })
        .on_conflict(
            OnConflict::columns([
                secrets::Column::Scope,
                secrets::Column::OwnerId,
                secrets::Column::Name,
            ])
            .update_columns([
                secrets::Column::Ciphertext,
                secrets::Column::Nonce,
                secrets::Column::DataKey,
                secrets::Column::KekId,
                secrets::Column::UpdatedAt,
                secrets::Column::UpdatedBy,
            ])
            .to_owned(),
        )
        .exec(&self.db)
        .await?;
        Ok(!existed)
    }

    /// The secrets of a repository or account, by name. Never their values.
    pub async fn secrets_of(
        &self,
        scope: SecretScope,
        owner_id: &str,
    ) -> Result<Vec<SecretMeta>, Error> {
        let rows = secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .order_by_asc(secrets::Column::Name)
            .all(&self.db)
            .await?;
        let mut reach: std::collections::HashMap<String, Vec<String>> = Default::default();
        if scope == SecretScope::Account && !rows.is_empty() {
            for r in secret_repos::Entity::find()
                .filter(secret_repos::Column::SecretId.is_in(rows.iter().map(|m| m.id.as_str())))
                .order_by_asc(secret_repos::Column::RepoId)
                .all(&self.db)
                .await?
            {
                reach.entry(r.secret_id).or_default().push(r.repo_id);
            }
        }
        Ok(rows
            .into_iter()
            .map(|m| SecretMeta {
                repositories: (scope == SecretScope::Account)
                    .then(|| reach.remove(&m.id).unwrap_or_default()),
                name: m.name,
                created_at: m.created_at,
                updated_at: m.updated_at,
                updated_by: m.updated_by,
            })
            .collect())
    }

    /// Sets which repositories an account secret reaches, replacing what it reached. False if
    /// the account has no secret of that name. The caller checks the repositories are the
    /// account's.
    pub async fn set_secret_reach(
        &self,
        account_id: &str,
        name: &str,
        repo_ids: &[String],
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        let mut q = secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(SecretScope::Account.as_str()))
            .filter(secrets::Column::OwnerId.eq(account_id))
            .filter(secrets::Column::Name.eq(name));
        // Held until this commits, so a delete in between can't leave reach rows behind. SQLite
        // has one writer at a time already (begin_write).
        if self.backend() == crate::Backend::Postgres {
            q = q.lock_exclusive();
        }
        let Some(secret) = q.one(&txn).await? else {
            return Ok(false);
        };
        secret_repos::Entity::delete_many()
            .filter(secret_repos::Column::SecretId.eq(secret.id.as_str()))
            .exec(&txn)
            .await?;
        let mut ids: Vec<&String> = repo_ids.iter().collect();
        ids.sort();
        ids.dedup();
        if !ids.is_empty() {
            secret_repos::Entity::insert_many(ids.into_iter().map(|r| secret_repos::ActiveModel {
                secret_id: Set(secret.id.clone()),
                repo_id: Set(r.clone()),
            }))
            .exec(&txn)
            .await?;
        }
        txn.commit().await?;
        Ok(true)
    }

    /// How many reach rows there are, across every secret: none should outlive its secret.
    pub async fn secret_reach_rows(&self) -> Result<u64, Error> {
        use sea_orm::PaginatorTrait;
        Ok(secret_repos::Entity::find().count(&self.db).await?)
    }

    /// The sealed secrets of an account with these names that reach this repository (a job of
    /// it names them; HAL-2364). One that exists but doesn't reach it is not returned.
    pub async fn sealed_account_secrets_for(
        &self,
        account_id: &str,
        repo_id: &str,
        names: &[String],
    ) -> Result<Vec<SealedSecret>, Error> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let reaching: Vec<String> = secret_repos::Entity::find()
            .select_only()
            .column(secret_repos::Column::SecretId)
            .filter(secret_repos::Column::RepoId.eq(repo_id))
            .into_tuple()
            .all(&self.db)
            .await?;
        if reaching.is_empty() {
            return Ok(Vec::new());
        }
        Ok(secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(SecretScope::Account.as_str()))
            .filter(secrets::Column::OwnerId.eq(account_id))
            .filter(secrets::Column::Id.is_in(reaching.iter().map(String::as_str)))
            .filter(secrets::Column::Name.is_in(names.iter().map(String::as_str)))
            .all(&self.db)
            .await?
            .into_iter()
            .map(sealed)
            .collect())
    }

    /// The names of an account's secrets with these names that exist but don't reach this
    /// repository: so a job is told why it lacks one, not that it isn't set.
    pub async fn account_secrets_not_reaching(
        &self,
        account_id: &str,
        repo_id: &str,
        names: &[String],
    ) -> Result<Vec<String>, Error> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let found = secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(SecretScope::Account.as_str()))
            .filter(secrets::Column::OwnerId.eq(account_id))
            .filter(secrets::Column::Name.is_in(names.iter().map(String::as_str)))
            .all(&self.db)
            .await?;
        let mut out = Vec::new();
        for m in found {
            let reaches = secret_repos::Entity::find_by_id((m.id.clone(), repo_id.to_owned()))
                .one(&self.db)
                .await?
                .is_some();
            if !reaches {
                out.push(m.name);
            }
        }
        Ok(out)
    }

    /// Deletes a secret. Whether there was one.
    pub async fn delete_secret(
        &self,
        scope: SecretScope,
        owner_id: &str,
        name: &str,
    ) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        let found = secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .filter(secrets::Column::Name.eq(name))
            .one(&txn)
            .await?;
        let Some(found) = found else {
            return Ok(false);
        };
        // Its reach goes with it, so a new secret of the same name starts reaching nothing.
        secret_repos::Entity::delete_many()
            .filter(secret_repos::Column::SecretId.eq(found.id.as_str()))
            .exec(&txn)
            .await?;
        secrets::Entity::delete_by_id(found.id).exec(&txn).await?;
        txn.commit().await?;
        Ok(true)
    }

    /// The sealed secrets of a repository or account with these names (for a job that names
    /// them; HAL-2343).
    pub async fn sealed_secrets(
        &self,
        scope: SecretScope,
        owner_id: &str,
        names: &[String],
    ) -> Result<Vec<SealedSecret>, Error> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        Ok(secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .filter(secrets::Column::Name.is_in(names.iter().map(String::as_str)))
            .all(&self.db)
            .await?
            .into_iter()
            .map(sealed)
            .collect())
    }

    /// Every sealed secret under one key-encryption key, to re-seal their data keys with another
    /// (rotating the KEK).
    pub async fn secrets_sealed_with(
        &self,
        kek_id: &str,
    ) -> Result<Vec<(String, SecretScope, String, SealedSecret)>, Error> {
        Ok(secrets::Entity::find()
            .filter(secrets::Column::KekId.eq(kek_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| {
                let scope = if m.scope == "account" {
                    SecretScope::Account
                } else {
                    SecretScope::Repo
                };
                (m.id.clone(), scope, m.owner_id.clone(), sealed(m))
            })
            .collect())
    }

    /// Replaces a secret's sealed data key (rotating the KEK); its value is untouched.
    pub async fn reseal_secret_key(
        &self,
        id: &str,
        data_key: &str,
        kek_id: &str,
    ) -> Result<(), Error> {
        if let Some(m) = secrets::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        {
            let mut a: secrets::ActiveModel = m.into();
            a.data_key = Set(data_key.to_owned());
            a.kek_id = Set(kek_id.to_owned());
            a.update(&self.db).await?;
        }
        Ok(())
    }
}

fn sealed(m: secrets::Model) -> SealedSecret {
    SealedSecret {
        name: m.name,
        ciphertext: m.ciphertext,
        nonce: m.nonce,
        data_key: m.data_key,
        kek_id: m.kek_id,
    }
}
