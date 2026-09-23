//! The device flow (RFC 8628): pending device authorizations, device sessions with rotating
//! refresh tokens, and the SSH keys a device can register on approval.
//!
//! Every state change is a conditional update, so concurrent polls, approvals and refreshes
//! each succeed at most once.

use chrono::{DateTime, Duration, Utc};
use lorx_core::Session;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set, SqlErr,
    sea_query::{Expr, ExprTrait},
};

use crate::{
    Error, Store,
    entity::{device_authorizations, refresh_tokens, sessions, ssh_keys, tokens},
    new_id,
};

/// What a device says about itself when it asks to sign in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceClient {
    pub id: String,
    pub name: String,
    pub version: String,
    pub host: String,
    pub os: String,
    pub arch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceStatus {
    Pending,
    Approved,
    Denied,
    /// Approved, and the device has collected its tokens.
    Consumed,
}

impl DeviceStatus {
    fn as_str(self) -> &'static str {
        match self {
            DeviceStatus::Pending => "pending",
            DeviceStatus::Approved => "approved",
            DeviceStatus::Denied => "denied",
            DeviceStatus::Consumed => "consumed",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "approved" => DeviceStatus::Approved,
            "denied" => DeviceStatus::Denied,
            "consumed" => DeviceStatus::Consumed,
            _ => DeviceStatus::Pending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAuthorization {
    pub id: String,
    pub user_code: String,
    pub client: DeviceClient,
    pub scopes: String,
    pub ip: Option<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub interval_secs: i32,
    pub last_polled_at: Option<DateTime<Utc>>,
    pub status: DeviceStatus,
    pub user_id: Option<String>,
    pub ssh_key: Option<String>,
}

fn device(m: device_authorizations::Model) -> DeviceAuthorization {
    DeviceAuthorization {
        id: m.id,
        user_code: m.user_code,
        client: DeviceClient {
            id: m.client_id,
            name: m.client_name,
            version: m.client_version,
            host: m.client_host,
            os: m.client_os,
            arch: m.client_arch,
        },
        scopes: m.scopes,
        ip: m.ip,
        created_at: m.created_at,
        expires_at: m.expires_at,
        interval_secs: m.interval_secs,
        last_polled_at: m.last_polled_at,
        status: DeviceStatus::parse(&m.status),
        user_id: m.user_id,
        ssh_key: m.ssh_key,
    }
}

pub struct NewDeviceAuthorization<'a> {
    pub device_code_hash: &'a str,
    pub user_code: &'a str,
    pub client: &'a DeviceClient,
    pub scopes: &'a str,
    pub ip: Option<&'a str>,
    pub ttl: Duration,
    pub interval_secs: i32,
}

/// The outcome of one poll by a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    Unknown,
    Expired,
    /// Polled sooner than the interval allows; the interval has grown by 5 seconds.
    SlowDown,
    Pending,
    Denied,
    /// Approved: this poll claimed it (no other poll will). Carries the approving user and
    /// the authorization.
    Approved(Box<DeviceAuthorization>),
    /// Already collected by an earlier poll.
    AlreadyUsed,
}

/// The outcome of presenting a refresh token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    Invalid,
    /// A token that was already used: its family and session have been revoked.
    Reused,
    Ok {
        session_id: String,
        user_id: String,
        family_id: String,
    },
}

pub struct NewSshKey<'a> {
    pub user_id: &'a str,
    /// `signing` (commits) or `auth` (git over SSH, HAL-1432).
    pub kind: &'a str,
    pub title: &'a str,
    pub public_key: &'a str,
    pub fingerprint: &'a str,
}

impl Store {
    // ---- device authorizations -------------------------------------------------------------

    /// Records a device's request to sign in. Fails with a unique violation (as
    /// [`Error::Db`]) in the unlikely case the user code collides; callers draw again.
    pub async fn create_device_authorization(
        &self,
        d: NewDeviceAuthorization<'_>,
    ) -> Result<Option<DeviceAuthorization>, Error> {
        let now = Utc::now();
        let res = device_authorizations::ActiveModel {
            id: Set(new_id()),
            device_code_hash: Set(d.device_code_hash.to_owned()),
            user_code: Set(d.user_code.to_owned()),
            client_id: Set(d.client.id.clone()),
            scopes: Set(d.scopes.chars().take(200).collect()),
            client_name: Set(d.client.name.chars().take(64).collect()),
            client_version: Set(d.client.version.chars().take(64).collect()),
            client_host: Set(d.client.host.chars().take(128).collect()),
            client_os: Set(d.client.os.chars().take(64).collect()),
            client_arch: Set(d.client.arch.chars().take(32).collect()),
            ip: Set(d.ip.map(str::to_owned)),
            created_at: Set(now),
            expires_at: Set(now + d.ttl),
            interval_secs: Set(d.interval_secs),
            last_polled_at: Set(None),
            status: Set(DeviceStatus::Pending.as_str().to_owned()),
            user_id: Set(None),
            ssh_key: Set(None),
            decided_at: Set(None),
        }
        .insert(&self.db)
        .await;
        match res {
            Ok(m) => Ok(Some(device(m))),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// A device authorization by its user code (as stored: 8 characters, no dash).
    pub async fn device_by_user_code(
        &self,
        user_code: &str,
    ) -> Result<Option<DeviceAuthorization>, Error> {
        Ok(device_authorizations::Entity::find()
            .filter(device_authorizations::Column::UserCode.eq(user_code))
            .one(&self.db)
            .await?
            .map(device))
    }

    /// One poll by the device holding `device_code_hash`, applying RFC 8628's rules: too soon
    /// is `SlowDown` (and the interval grows), and an approval is handed out exactly once.
    pub async fn poll_device(&self, device_code_hash: &str) -> Result<Poll, Error> {
        let now = Utc::now();
        let Some(m) = device_authorizations::Entity::find()
            .filter(device_authorizations::Column::DeviceCodeHash.eq(device_code_hash))
            .one(&self.db)
            .await?
        else {
            return Ok(Poll::Unknown);
        };
        if m.expires_at <= now && m.status != DeviceStatus::Consumed.as_str() {
            return Ok(Poll::Expired);
        }
        // Record this poll, but only if the interval has passed since the last one.
        let interval = Duration::seconds(i64::from(m.interval_secs));
        let polled = device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::LastPolledAt,
                Expr::value(now),
            )
            .filter(device_authorizations::Column::Id.eq(m.id.clone()))
            .filter(
                sea_orm::Condition::any()
                    .add(device_authorizations::Column::LastPolledAt.is_null())
                    .add(device_authorizations::Column::LastPolledAt.lte(now - interval)),
            )
            .exec(&self.db)
            .await?;
        if polled.rows_affected == 0 {
            device_authorizations::Entity::update_many()
                .col_expr(
                    device_authorizations::Column::IntervalSecs,
                    Expr::col(device_authorizations::Column::IntervalSecs).add(5),
                )
                .col_expr(
                    device_authorizations::Column::LastPolledAt,
                    Expr::value(now),
                )
                .filter(device_authorizations::Column::Id.eq(m.id.clone()))
                .exec(&self.db)
                .await?;
            return Ok(Poll::SlowDown);
        }
        match DeviceStatus::parse(&m.status) {
            DeviceStatus::Pending => Ok(Poll::Pending),
            DeviceStatus::Denied => Ok(Poll::Denied),
            DeviceStatus::Consumed => Ok(Poll::AlreadyUsed),
            DeviceStatus::Approved => {
                let claimed = device_authorizations::Entity::update_many()
                    .col_expr(
                        device_authorizations::Column::Status,
                        Expr::value(DeviceStatus::Consumed.as_str()),
                    )
                    .filter(device_authorizations::Column::Id.eq(m.id.clone()))
                    .filter(
                        device_authorizations::Column::Status.eq(DeviceStatus::Approved.as_str()),
                    )
                    .exec(&self.db)
                    .await?;
                if claimed.rows_affected == 1 {
                    Ok(Poll::Approved(Box::new(device(m))))
                } else {
                    Ok(Poll::AlreadyUsed)
                }
            }
        }
    }

    /// Approves (with `user_id`, and an optional SSH signing key to register) or denies a
    /// pending, live authorization. False if it was not pending or has expired.
    pub async fn decide_device(
        &self,
        id: &str,
        approve_as: Option<&str>,
        ssh_key: Option<&str>,
    ) -> Result<bool, Error> {
        let now = Utc::now();
        let status = if approve_as.is_some() {
            DeviceStatus::Approved
        } else {
            DeviceStatus::Denied
        };
        let res = device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::Status,
                Expr::value(status.as_str()),
            )
            .col_expr(
                device_authorizations::Column::UserId,
                Expr::value(approve_as.map(str::to_owned)),
            )
            .col_expr(
                device_authorizations::Column::SshKey,
                Expr::value(ssh_key.map(str::to_owned)),
            )
            .col_expr(device_authorizations::Column::DecidedAt, Expr::value(now))
            .filter(device_authorizations::Column::Id.eq(id))
            .filter(device_authorizations::Column::Status.eq(DeviceStatus::Pending.as_str()))
            .filter(device_authorizations::Column::ExpiresAt.gt(now))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Removes authorizations that expired over a day ago (kept that long so a late poll still
    /// gets `expired_token` rather than an unknown code).
    pub async fn delete_old_device_authorizations(&self) -> Result<u64, Error> {
        Ok(device_authorizations::Entity::delete_many()
            .filter(device_authorizations::Column::ExpiresAt.lte(Utc::now() - Duration::days(1)))
            .exec(&self.db)
            .await?
            .rows_affected)
    }

    // ---- device sessions and refresh tokens ------------------------------------------------

    /// A session that is neither revoked nor expired.
    pub async fn live_session(&self, id: &str) -> Result<Option<Session>, Error> {
        let now = Utc::now();
        let Some(m) = sessions::Entity::find_by_id(id.to_owned())
            .filter(sessions::Column::RevokedAt.is_null())
            .filter(sessions::Column::ExpiresAt.gt(now))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        Ok(Some(crate::accounts::session_model(m)))
    }

    /// Keeps a device session alive until `until` and marks it used.
    pub async fn extend_session(&self, id: &str, until: DateTime<Utc>) -> Result<(), Error> {
        sessions::Entity::update_many()
            .col_expr(sessions::Column::ExpiresAt, Expr::value(until))
            .col_expr(sessions::Column::LastUsedAt, Expr::value(Utc::now()))
            .filter(sessions::Column::Id.eq(id))
            .filter(sessions::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Revokes a session with everything that hangs off it: its access tokens and refresh
    /// tokens.
    pub async fn revoke_device_session(&self, session_id: &str) -> Result<(), Error> {
        let now = Utc::now();
        sessions::Entity::update_many()
            .col_expr(sessions::Column::RevokedAt, Expr::value(now))
            .filter(sessions::Column::Id.eq(session_id))
            .filter(sessions::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        tokens::Entity::update_many()
            .col_expr(tokens::Column::RevokedAt, Expr::value(now))
            .filter(tokens::Column::SessionId.eq(session_id))
            .filter(tokens::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::UsedAt, Expr::value(now))
            .filter(refresh_tokens::Column::SessionId.eq(session_id))
            .filter(refresh_tokens::Column::UsedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(())
    }

    pub async fn create_refresh_token(
        &self,
        family_id: &str,
        session_id: &str,
        user_id: &str,
        token_hash: &str,
        ttl: Duration,
    ) -> Result<(), Error> {
        let now = Utc::now();
        refresh_tokens::ActiveModel {
            id: Set(new_id()),
            family_id: Set(family_id.to_owned()),
            session_id: Set(session_id.to_owned()),
            user_id: Set(user_id.to_owned()),
            token_hash: Set(token_hash.to_owned()),
            created_at: Set(now),
            expires_at: Set(now + ttl),
            used_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(())
    }

    /// Spends a refresh token. A token that was already spent means it leaked (or a client
    /// retried with an old one): its whole family and session are revoked, so whoever holds
    /// the newer token is signed out too and must sign in again.
    pub async fn use_refresh_token(&self, token_hash: &str) -> Result<Refresh, Error> {
        let now = Utc::now();
        let Some(m) = refresh_tokens::Entity::find()
            .filter(refresh_tokens::Column::TokenHash.eq(token_hash))
            .one(&self.db)
            .await?
        else {
            return Ok(Refresh::Invalid);
        };
        let spent = refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::UsedAt, Expr::value(now))
            .filter(refresh_tokens::Column::Id.eq(m.id.clone()))
            .filter(refresh_tokens::Column::UsedAt.is_null())
            .exec(&self.db)
            .await?;
        if spent.rows_affected == 0 {
            self.revoke_device_session(&m.session_id).await?;
            return Ok(Refresh::Reused);
        }
        if m.expires_at <= now || self.live_session(&m.session_id).await?.is_none() {
            return Ok(Refresh::Invalid);
        }
        Ok(Refresh::Ok {
            session_id: m.session_id,
            user_id: m.user_id,
            family_id: m.family_id,
        })
    }

    /// The session a refresh token belongs to, used or not.
    pub async fn refresh_token_session(&self, token_hash: &str) -> Result<Option<String>, Error> {
        Ok(refresh_tokens::Entity::find()
            .filter(refresh_tokens::Column::TokenHash.eq(token_hash))
            .one(&self.db)
            .await?
            .map(|m| m.session_id))
    }

    // ---- SSH keys --------------------------------------------------------------------------

    /// Adds a public key to an account. Adding one it already has (same kind and fingerprint)
    /// is a no-op. Returns whether a key was added.
    pub async fn add_ssh_key(&self, k: NewSshKey<'_>) -> Result<bool, Error> {
        let res = ssh_keys::ActiveModel {
            id: Set(new_id()),
            user_id: Set(k.user_id.to_owned()),
            kind: Set(k.kind.to_owned()),
            title: Set(k.title.chars().take(128).collect()),
            public_key: Set(k.public_key.to_owned()),
            fingerprint: Set(k.fingerprint.to_owned()),
            created_at: Set(Utc::now()),
            last_used_at: Set(None),
        }
        .insert(&self.db)
        .await;
        match res {
            Ok(_) => Ok(true),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// `(kind, title, fingerprint)` for every key on the account.
    pub async fn ssh_keys_of(&self, user_id: &str) -> Result<Vec<(String, String, String)>, Error> {
        Ok(ssh_keys::Entity::find()
            .filter(ssh_keys::Column::UserId.eq(user_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|k| (k.kind, k.title, k.fingerprint))
            .collect())
    }
}
