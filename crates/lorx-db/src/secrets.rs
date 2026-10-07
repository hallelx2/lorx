//! Secrets for actions (HAL-2342): stored sealed, listed by name, never read back by a person.
//! Sealing and opening happen in the server, which holds the key-encryption key; this layer
//! only stores what it is given.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, sea_query::OnConflict,
};

use crate::{
    entity::secrets,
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
        Ok(secrets::Entity::find()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .order_by_asc(secrets::Column::Name)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| SecretMeta {
                name: m.name,
                created_at: m.created_at,
                updated_at: m.updated_at,
                updated_by: m.updated_by,
            })
            .collect())
    }

    /// Deletes a secret. Whether there was one.
    pub async fn delete_secret(
        &self,
        scope: SecretScope,
        owner_id: &str,
        name: &str,
    ) -> Result<bool, Error> {
        let res = secrets::Entity::delete_many()
            .filter(secrets::Column::Scope.eq(scope.as_str()))
            .filter(secrets::Column::OwnerId.eq(owner_id))
            .filter(secrets::Column::Name.eq(name))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected > 0)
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
