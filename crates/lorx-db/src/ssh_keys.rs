//! SSH public keys on accounts (HAL-1485): what they may be used for, one account per key.
//!
//! A fingerprint is unique across the server. A key that authenticates git over SSH names
//! exactly one account, and a signature made with it names exactly one signer.

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set,
    SqlErr,
    sea_query::{Expr, ExprTrait},
};

use crate::{Error, Store, entity::ssh_keys, new_id};

/// What a key may be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUse {
    /// Git over SSH.
    Auth,
    /// Commit and tag signatures.
    Signing,
    Both,
}

impl KeyUse {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyUse::Auth => "auth",
            KeyUse::Signing => "signing",
            KeyUse::Both => "both",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auth" => Some(KeyUse::Auth),
            "signing" => Some(KeyUse::Signing),
            "both" => Some(KeyUse::Both),
            _ => None,
        }
    }

    pub fn authenticates(self) -> bool {
        matches!(self, KeyUse::Auth | KeyUse::Both)
    }

    pub fn signs(self) -> bool {
        matches!(self, KeyUse::Signing | KeyUse::Both)
    }

    /// Both uses together, as one key used both ways ends up.
    pub fn with(self, other: KeyUse) -> KeyUse {
        if self == other { self } else { KeyUse::Both }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKey {
    pub id: String,
    pub user_id: String,
    pub usage: KeyUse,
    pub title: String,
    /// Canonical OpenSSH form, `<algorithm> <base64>`, without a comment.
    pub public_key: String,
    /// `SHA256:…`
    pub fingerprint: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

fn key(m: ssh_keys::Model) -> SshKey {
    SshKey {
        // An unknown value cannot come from this code; read it as the narrowest use.
        usage: KeyUse::parse(&m.kind).unwrap_or(KeyUse::Signing),
        id: m.id,
        user_id: m.user_id,
        title: m.title,
        public_key: m.public_key,
        fingerprint: m.fingerprint,
        created_at: m.created_at,
        last_used_at: m.last_used_at,
    }
}

pub struct NewSshKey<'a> {
    pub user_id: &'a str,
    pub usage: KeyUse,
    pub title: &'a str,
    pub public_key: &'a str,
    pub fingerprint: &'a str,
}

/// Why a key could not be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddKeyError {
    /// This account already has it (the existing key).
    AlreadyYours(Box<SshKey>),
    /// Another account has it.
    InUse,
}

impl Store {
    /// The account's keys, newest first.
    pub async fn ssh_keys_of(&self, user_id: &str) -> Result<Vec<SshKey>, Error> {
        Ok(ssh_keys::Entity::find()
            .filter(ssh_keys::Column::UserId.eq(user_id))
            .order_by_desc(ssh_keys::Column::CreatedAt)
            .order_by_desc(ssh_keys::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(key)
            .collect())
    }

    /// One of the account's keys.
    pub async fn ssh_key_of(&self, user_id: &str, id: &str) -> Result<Option<SshKey>, Error> {
        Ok(ssh_keys::Entity::find_by_id(id.to_owned())
            .filter(ssh_keys::Column::UserId.eq(user_id))
            .one(&self.db)
            .await?
            .map(key))
    }

    /// The key with this fingerprint, whoever holds it.
    pub async fn ssh_key_by_fingerprint(&self, fingerprint: &str) -> Result<Option<SshKey>, Error> {
        Ok(ssh_keys::Entity::find()
            .filter(ssh_keys::Column::Fingerprint.eq(fingerprint))
            .one(&self.db)
            .await?
            .map(key))
    }

    /// The keys with any of these fingerprints.
    pub async fn ssh_keys_by_fingerprints(
        &self,
        fingerprints: &[String],
    ) -> Result<Vec<SshKey>, Error> {
        if fingerprints.is_empty() {
            return Ok(Vec::new());
        }
        Ok(ssh_keys::Entity::find()
            .filter(ssh_keys::Column::Fingerprint.is_in(fingerprints.iter().cloned()))
            .all(&self.db)
            .await?
            .into_iter()
            .map(key)
            .collect())
    }

    /// Adds a key. A fingerprint already on the server, on this account or another, is refused.
    pub async fn add_ssh_key(
        &self,
        k: NewSshKey<'_>,
    ) -> Result<Result<SshKey, AddKeyError>, Error> {
        let res = insert_key(&self.db, &k).await;
        match res {
            Ok(m) => Ok(Ok(key(m))),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => Ok(Err(
                match self.ssh_key_by_fingerprint(k.fingerprint).await? {
                    Some(existing) if existing.user_id == k.user_id => {
                        AddKeyError::AlreadyYours(Box::new(existing))
                    }
                    _ => AddKeyError::InUse,
                },
            )),
            Err(e) => Err(e.into()),
        }
    }

    /// Renames a key or changes its use. `None` if the account has no such key.
    pub async fn update_ssh_key(
        &self,
        user_id: &str,
        id: &str,
        title: Option<&str>,
        usage: Option<KeyUse>,
    ) -> Result<Option<SshKey>, Error> {
        let mut q = ssh_keys::Entity::update_many()
            .filter(ssh_keys::Column::Id.eq(id))
            .filter(ssh_keys::Column::UserId.eq(user_id));
        if let Some(t) = title {
            q = q.col_expr(
                ssh_keys::Column::Title,
                Expr::value(t.chars().take(128).collect::<String>()),
            );
        }
        if let Some(u) = usage {
            q = q.col_expr(ssh_keys::Column::Kind, Expr::value(u.as_str()));
        }
        if title.is_some() || usage.is_some() {
            q.exec(&self.db).await?;
        }
        self.ssh_key_of(user_id, id).await
    }

    /// Removes one of the account's keys. Whether there was one.
    pub async fn delete_ssh_key(&self, user_id: &str, id: &str) -> Result<bool, Error> {
        Ok(ssh_keys::Entity::delete_many()
            .filter(ssh_keys::Column::Id.eq(id))
            .filter(ssh_keys::Column::UserId.eq(user_id))
            .exec(&self.db)
            .await?
            .rows_affected
            == 1)
    }

    /// Records that a key was just used, at most once a minute.
    pub async fn touch_ssh_key(&self, id: &str) -> Result<(), Error> {
        let now = Utc::now();
        ssh_keys::Entity::update_many()
            .col_expr(ssh_keys::Column::LastUsedAt, Expr::value(now))
            .filter(ssh_keys::Column::Id.eq(id))
            .filter(
                ssh_keys::Column::LastUsedAt
                    .is_null()
                    .or(ssh_keys::Column::LastUsedAt.lt(now - chrono::Duration::minutes(1))),
            )
            .exec(&self.db)
            .await?;
        Ok(())
    }
}

pub(crate) async fn insert_key(
    db: &impl ConnectionTrait,
    k: &NewSshKey<'_>,
) -> Result<ssh_keys::Model, sea_orm::DbErr> {
    ssh_keys::ActiveModel {
        id: Set(new_id()),
        user_id: Set(k.user_id.to_owned()),
        kind: Set(k.usage.as_str().to_owned()),
        title: Set(k.title.chars().take(128).collect()),
        public_key: Set(k.public_key.to_owned()),
        fingerprint: Set(k.fingerprint.to_owned()),
        created_at: Set(Utc::now()),
        last_used_at: Set(None),
    }
    .insert(db)
    .await
}

/// Inside a device approval: offers the device's key for signing. A key already on this
/// account for git over SSH becomes `both`; one on another account is left alone. Whether
/// the account's signing keys changed.
pub(crate) async fn offer_signing_key(
    db: &impl ConnectionTrait,
    user_id: &str,
    title: &str,
    public_key: &str,
    fingerprint: &str,
) -> Result<bool, sea_orm::DbErr> {
    let existing = ssh_keys::Entity::find()
        .filter(ssh_keys::Column::Fingerprint.eq(fingerprint))
        .one(db)
        .await?;
    match existing {
        None => {
            insert_key(
                db,
                &NewSshKey {
                    user_id,
                    usage: KeyUse::Signing,
                    title,
                    public_key,
                    fingerprint,
                },
            )
            .await?;
            Ok(true)
        }
        Some(k) if k.user_id == user_id => {
            let usage = KeyUse::parse(&k.kind).unwrap_or(KeyUse::Signing);
            if usage.signs() {
                return Ok(false);
            }
            ssh_keys::Entity::update_many()
                .col_expr(
                    ssh_keys::Column::Kind,
                    Expr::value(usage.with(KeyUse::Signing).as_str()),
                )
                .filter(ssh_keys::Column::Id.eq(k.id))
                .exec(db)
                .await?;
            Ok(true)
        }
        Some(_) => Ok(false),
    }
}
