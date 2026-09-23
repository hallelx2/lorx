//! The device flow (RFC 8628): pending device authorizations, device sessions with rotating
//! refresh tokens, and the SSH keys a device can register on approval.
//!
//! Every state change is a conditional update, so concurrent polls, approvals and refreshes
//! each succeed at most once.

use chrono::{DateTime, Duration, Utc};
use lorx_core::Session;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set, SqlErr,
    TransactionTrait,
    sea_query::{Expr, ExprTrait},
};

use crate::{
    Error, Store,
    entity::{device_authorizations, refresh_tokens, sessions, ssh_keys, tokens, users},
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
    /// The public key the device offered for signing, canonical OpenSSH text.
    pub ssh_key: Option<String>,
    pub ssh_key_fingerprint: Option<String>,
    /// Whether approving added that key to the account.
    pub ssh_key_added: bool,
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
        ssh_key_fingerprint: m.ssh_key_fingerprint,
        ssh_key_added: m.ssh_key_added,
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
    /// A signing key the device offers: canonical text and fingerprint, already validated.
    pub ssh_key: Option<(&'a str, &'a str)>,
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
    /// Approved and not yet collected: collect it with [`Store::finish_device_signin`], which
    /// only one caller can do.
    Approved(Box<DeviceAuthorization>),
    /// Already collected by an earlier poll.
    AlreadyUsed,
}

/// The outcome of presenting a refresh token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    /// Unknown, expired, revoked, or its session or user is gone. Also a token rotated moments
    /// ago (within the grace the caller gives): a concurrent retry, not theft, so nothing is
    /// revoked.
    Invalid,
    /// A token used earlier than that: it leaked. Its family and session have been revoked.
    Reused { user_id: String, session_id: String },
    /// Rotated: the new pair is stored.
    Rotated {
        session_id: String,
        user_id: String,
        session_name: String,
    },
}

/// A new access token and refresh token, hashed, for [`Store::finish_device_signin`] and
/// [`Store::rotate_refresh_token`].
pub struct NewDeviceTokens<'a> {
    pub access_hash: &'a str,
    pub access_last4: &'a str,
    pub access_ttl: Duration,
    /// The device permissions, serialised.
    pub permissions: &'a str,
    pub refresh_hash: &'a str,
    pub refresh_ttl: Duration,
    /// The longest a device session may live from its creation, however often it refreshes.
    pub session_max: Duration,
}

/// The device session to create at sign-in.
pub struct NewDeviceSession<'a> {
    pub name: &'a str,
    pub ip: Option<&'a str>,
    pub user_agent: &'a str,
    /// An unusable cookie hash (device sessions are reached through tokens only).
    pub token_hash: &'a str,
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
            ssh_key: Set(d.ssh_key.map(|(k, _)| k.to_owned())),
            ssh_key_fingerprint: Set(d.ssh_key.map(|(_, f)| f.to_owned())),
            ssh_key_added: Set(false),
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
                    // A second of slack, so network jitter on a well-behaved client is not mistaken
                    // for polling too fast.
                    .add(
                        device_authorizations::Column::LastPolledAt
                            .lte(now - interval + Duration::seconds(1)),
                    ),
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
            // Collecting it is `finish_device_signin`'s job, in the same transaction that creates
            // the session, so a failure never burns the approval and two polls never both win.
            DeviceStatus::Approved => Ok(Poll::Approved(Box::new(device(m)))),
        }
    }

    /// Approves a pending, live authorization as `user_id`, in one transaction with adding the
    /// key the device offered (when `add_key` and there is one). `None` if it was not pending or
    /// has expired; otherwise whether a key was added (false if the account already had it).
    pub async fn approve_device(
        &self,
        id: &str,
        user_id: &str,
        add_key: bool,
        key_title: &str,
    ) -> Result<Option<bool>, Error> {
        let now = Utc::now();
        let txn = self.db.begin().await?;
        let decided = device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::Status,
                Expr::value(DeviceStatus::Approved.as_str()),
            )
            .col_expr(device_authorizations::Column::UserId, Expr::value(user_id))
            .col_expr(device_authorizations::Column::DecidedAt, Expr::value(now))
            .filter(device_authorizations::Column::Id.eq(id))
            .filter(device_authorizations::Column::Status.eq(DeviceStatus::Pending.as_str()))
            .filter(device_authorizations::Column::ExpiresAt.gt(now))
            .exec(&txn)
            .await?;
        if decided.rows_affected != 1 {
            return Ok(None);
        }
        let row = device_authorizations::Entity::find_by_id(id.to_owned())
            .one(&txn)
            .await?
            .ok_or(Error::PendingGone)?;
        let mut added = false;
        if add_key && let (Some(key), Some(fingerprint)) = (&row.ssh_key, &row.ssh_key_fingerprint)
        {
            let exists = ssh_keys::Entity::find()
                .filter(ssh_keys::Column::UserId.eq(user_id))
                .filter(ssh_keys::Column::Fingerprint.eq(fingerprint.clone()))
                .filter(ssh_keys::Column::Kind.eq("signing"))
                .one(&txn)
                .await?
                .is_some();
            if !exists {
                ssh_keys::ActiveModel {
                    id: Set(new_id()),
                    user_id: Set(user_id.to_owned()),
                    kind: Set("signing".into()),
                    title: Set(key_title.chars().take(128).collect()),
                    public_key: Set(key.clone()),
                    fingerprint: Set(fingerprint.clone()),
                    created_at: Set(now),
                    last_used_at: Set(None),
                }
                .insert(&txn)
                .await?;
                added = true;
            }
        }
        device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::SshKeyAdded,
                Expr::value(added),
            )
            .filter(device_authorizations::Column::Id.eq(id))
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(Some(added))
    }

    /// Denies a pending, live authorization. False if it was not pending or has expired.
    pub async fn deny_device(&self, id: &str) -> Result<bool, Error> {
        let now = Utc::now();
        let res = device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::Status,
                Expr::value(DeviceStatus::Denied.as_str()),
            )
            .col_expr(device_authorizations::Column::DecidedAt, Expr::value(now))
            .filter(device_authorizations::Column::Id.eq(id))
            .filter(device_authorizations::Column::Status.eq(DeviceStatus::Pending.as_str()))
            .filter(device_authorizations::Column::ExpiresAt.gt(now))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Turns an approved authorization into a signed-in device, in one transaction: marks the
    /// approval collected, creates the device session, and stores its first access and refresh
    /// tokens. `None` if another poll collected it first. A failure leaves the approval
    /// uncollected, so the device's next poll can try again.
    pub async fn finish_device_signin(
        &self,
        d: &DeviceAuthorization,
        session: NewDeviceSession<'_>,
        t: NewDeviceTokens<'_>,
    ) -> Result<Option<Session>, Error> {
        let user_id = d.user_id.clone().ok_or(Error::PendingGone)?;
        let now = Utc::now();
        let txn = self.db.begin().await?;
        let claimed = device_authorizations::Entity::update_many()
            .col_expr(
                device_authorizations::Column::Status,
                Expr::value(DeviceStatus::Consumed.as_str()),
            )
            .filter(device_authorizations::Column::Id.eq(d.id.clone()))
            .filter(device_authorizations::Column::Status.eq(DeviceStatus::Approved.as_str()))
            .exec(&txn)
            .await?;
        if claimed.rows_affected != 1 {
            return Ok(None);
        }
        let refresh_ttl = Ord::min(t.refresh_ttl, t.session_max);
        let s = sessions::ActiveModel {
            id: Set(new_id()),
            user_id: Set(user_id.clone()),
            token_hash: Set(session.token_hash.to_owned()),
            method: Set(lorx_core::SignInMethod::DeviceCode.as_str().to_owned()),
            name: Set(session.name.chars().take(200).collect()),
            ip: Set(session.ip.map(str::to_owned)),
            user_agent: Set(Some(session.user_agent.chars().take(400).collect())),
            remember: Set(true),
            created_at: Set(now),
            last_used_at: Set(now),
            expires_at: Set(now + refresh_ttl),
            revoked_at: Set(None),
        }
        .insert(&txn)
        .await?;
        insert_device_tokens(
            &txn,
            &user_id,
            &s.id,
            &new_id(),
            &t,
            now + refresh_ttl,
            session.name,
        )
        .await?;
        txn.commit().await?;
        Ok(Some(crate::accounts::session_model(s)))
    }

    /// Spends a refresh token and, in the same transaction, stores the new pair and extends the
    /// session (never past `session_max` after it began).
    ///
    /// A token presented again within `grace` of its use is a concurrent retry: the
    /// answer is `Invalid` and nothing is revoked. Presented later, it leaked: the family and the
    /// session are revoked (`Reused`).
    pub async fn rotate_refresh_token(
        &self,
        token_hash: &str,
        grace: Duration,
        next: NewDeviceTokens<'_>,
    ) -> Result<Refresh, Error> {
        let now = Utc::now();
        let Some(m) = refresh_tokens::Entity::find()
            .filter(refresh_tokens::Column::TokenHash.eq(token_hash))
            .one(&self.db)
            .await?
        else {
            return Ok(Refresh::Invalid);
        };
        if m.revoked_at.is_some() || m.expires_at <= now {
            return Ok(Refresh::Invalid);
        }
        if let Some(used) = m.used_at {
            if now - used <= grace {
                return Ok(Refresh::Invalid);
            }
            self.revoke_device_session(&m.session_id).await?;
            return Ok(Refresh::Reused {
                user_id: m.user_id,
                session_id: m.session_id,
            });
        }
        let Some(session) = self.live_session(&m.session_id).await? else {
            return Ok(Refresh::Invalid);
        };
        let enabled = users::Entity::find_by_id(m.user_id.clone())
            .one(&self.db)
            .await?
            .is_some_and(|u| u.disabled_at.is_none());
        if !enabled {
            return Ok(Refresh::Invalid);
        }
        let txn = self.db.begin().await?;
        let spent = refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::UsedAt, Expr::value(now))
            .filter(refresh_tokens::Column::Id.eq(m.id.clone()))
            .filter(refresh_tokens::Column::UsedAt.is_null())
            .filter(refresh_tokens::Column::RevokedAt.is_null())
            .exec(&txn)
            .await?;
        if spent.rows_affected == 0 {
            // Another request spent it a moment ago: a concurrent retry.
            return Ok(Refresh::Invalid);
        }
        let until = Ord::min(
            now + next.refresh_ttl,
            session.created_at + next.session_max,
        );
        insert_device_tokens(
            &txn,
            &m.user_id,
            &m.session_id,
            &m.family_id,
            &next,
            until,
            &session.name,
        )
        .await?;
        sessions::Entity::update_many()
            .col_expr(sessions::Column::ExpiresAt, Expr::value(until))
            .col_expr(sessions::Column::LastUsedAt, Expr::value(now))
            .filter(sessions::Column::Id.eq(m.session_id.clone()))
            .filter(sessions::Column::RevokedAt.is_null())
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(Refresh::Rotated {
            session_id: m.session_id,
            user_id: m.user_id,
            session_name: session.name,
        })
    }

    /// Removes device tokens nobody can use any more: refresh tokens and access tokens expired,
    /// spent or revoked over a day ago. Returns how many rows went.
    pub async fn delete_dead_device_tokens(&self) -> Result<u64, Error> {
        let cutoff = Utc::now() - Duration::days(1);
        let refresh = refresh_tokens::Entity::delete_many()
            .filter(
                sea_orm::Condition::any()
                    .add(refresh_tokens::Column::ExpiresAt.lte(cutoff))
                    .add(refresh_tokens::Column::UsedAt.lte(cutoff))
                    .add(refresh_tokens::Column::RevokedAt.lte(cutoff)),
            )
            .exec(&self.db)
            .await?
            .rows_affected;
        let access = tokens::Entity::delete_many()
            .filter(tokens::Column::Kind.eq(lorx_core::TokenKind::Access.as_str()))
            .filter(
                sea_orm::Condition::any()
                    .add(tokens::Column::ExpiresAt.lte(cutoff))
                    .add(tokens::Column::RevokedAt.lte(cutoff)),
            )
            .exec(&self.db)
            .await?
            .rows_affected;
        Ok(refresh + access)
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
            .col_expr(refresh_tokens::Column::RevokedAt, Expr::value(now))
            .filter(refresh_tokens::Column::SessionId.eq(session_id))
            .filter(refresh_tokens::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(())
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

/// Stores an access token and a refresh token for a device session, inside the caller's
/// transaction.
async fn insert_device_tokens(
    db: &impl ConnectionTrait,
    user_id: &str,
    session_id: &str,
    family_id: &str,
    t: &NewDeviceTokens<'_>,
    refresh_until: DateTime<Utc>,
    name: &str,
) -> Result<(), Error> {
    let now = Utc::now();
    tokens::ActiveModel {
        id: Set(new_id()),
        user_id: Set(user_id.to_owned()),
        kind: Set(lorx_core::TokenKind::Access.as_str().to_owned()),
        name: Set(name.chars().take(100).collect()),
        secret_hash: Set(t.access_hash.to_owned()),
        last4: Set(t.access_last4.to_owned()),
        scope_kind: Set("all_mine".into()),
        scope_id: Set(None),
        permissions: Set(t.permissions.to_owned()),
        created_at: Set(now),
        expires_at: Set(now + t.access_ttl),
        max_expires_at: Set(now + t.access_ttl),
        last_used_at: Set(None),
        last_used_ip: Set(None),
        revoked_at: Set(None),
        session_id: Set(Some(session_id.to_owned())),
    }
    .insert(db)
    .await?;
    refresh_tokens::ActiveModel {
        id: Set(new_id()),
        family_id: Set(family_id.to_owned()),
        session_id: Set(session_id.to_owned()),
        user_id: Set(user_id.to_owned()),
        token_hash: Set(t.refresh_hash.to_owned()),
        created_at: Set(now),
        expires_at: Set(refresh_until),
        used_at: Set(None),
        revoked_at: Set(None),
    }
    .insert(db)
    .await?;
    Ok(())
}
