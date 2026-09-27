//! Accounts: users, emails, passwords, codes, resets, sessions, the audit log and the waitlist.

use chrono::{DateTime, Duration, Utc};
use lorx_core::{Actor, AuditEvent, Email, Session, SignInMethod, User};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, SqlErr, TransactionTrait,
    sea_query::{Expr, ExprTrait},
};

use crate::{
    Error, Store,
    entity::{
        audit_events, emails, password_credentials, password_resets, pending_signups, sessions,
        users, waitlist_entries,
    },
    new_id,
};

/// A sign-up waiting for its email address to be proven.
pub struct NewPendingSignup<'a> {
    pub email: &'a str,
    pub username: &'a str,
    pub name: &'a str,
    /// `personal` or `team`.
    pub kind: &'a str,
    /// For team sign-ups: the organisation to create once organisations exist (Step 1c).
    pub team_name: Option<&'a str>,
    /// `self` or `cloud`.
    pub plan: &'a str,
    pub password_hash: &'a str,
    pub nonce_hash: &'a str,
    pub code_hash: &'a str,
    /// The account that already holds this address, if any (see [`PendingSignup::existing_user_id`]).
    pub existing_user_id: Option<&'a str>,
    /// How long the current code works.
    pub code_ttl: Duration,
    /// How long the sign-up itself lasts, however many codes are sent.
    pub lifetime: Duration,
}

/// A live pending sign-up, as verification sees it.
#[derive(Debug, Clone)]
pub struct PendingSignup {
    pub id: String,
    pub email: String,
    pub username: String,
    pub name: String,
    pub plan: String,
    pub code_hash: String,
    /// The account that already held this address at sign-up. Such a sign-up behaves like any
    /// other (its code counts guesses, expires and can be resent) but never completes, so it
    /// reveals nothing about the address.
    pub existing_user_id: Option<String>,
    pub sends: i32,
    pub created_at: DateTime<Utc>,
    pub last_sent_at: DateTime<Utc>,
}

pub struct NewSession<'a> {
    pub user_id: &'a str,
    pub token_hash: &'a str,
    pub method: SignInMethod,
    pub name: &'a str,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub remember: bool,
    pub ttl: Duration,
}

pub struct NewAuditEvent<'a> {
    pub actor: Actor,
    pub action: &'a str,
    pub subject_user_id: Option<&'a str>,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub request_id: &'a str,
    pub details: serde_json::Value,
}

pub fn key(s: &str) -> String {
    s.trim().to_lowercase()
}

fn user(m: users::Model) -> User {
    User {
        id: m.id,
        username: m.username,
        name: m.name,
        created_at: m.created_at,
        verified_at: m.verified_at,
        disabled_at: m.disabled_at,
        security_stamp: m.security_stamp,
        plan: m.plan,
    }
}

fn pending(m: pending_signups::Model) -> PendingSignup {
    PendingSignup {
        id: m.id,
        email: m.email,
        username: m.username,
        name: m.name,
        plan: m.plan,
        code_hash: m.code_hash,
        existing_user_id: m.existing_user_id,
        sends: m.sends,
        created_at: m.created_at,
        last_sent_at: m.last_sent_at,
    }
}

/// A fresh security stamp: 16 random bytes as hex.
pub(crate) fn new_stamp() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

fn email(m: emails::Model) -> Email {
    Email {
        id: m.id,
        user_id: m.user_id,
        address: m.address,
        primary: m.is_primary,
        verified_at: m.verified_at,
    }
}

pub(crate) fn user_model(m: users::Model) -> User {
    user(m)
}

pub(crate) fn email_model(m: emails::Model) -> Email {
    email(m)
}

pub(crate) fn session_model(m: sessions::Model) -> Session {
    session(m)
}

fn session(m: sessions::Model) -> Session {
    Session {
        id: m.id,
        user_id: m.user_id,
        method: SignInMethod::parse(&m.method).unwrap_or(SignInMethod::Password),
        name: m.name,
        ip: m.ip,
        created_at: m.created_at,
        last_used_at: m.last_used_at,
        expires_at: m.expires_at,
        remember: m.remember,
    }
}

fn audit(m: audit_events::Model) -> AuditEvent {
    let actor = match (m.actor_kind.as_str(), m.actor_id) {
        ("user", Some(id)) => Actor::User { id },
        ("system", _) => Actor::System,
        _ => Actor::Anonymous,
    };
    AuditEvent {
        id: m.id,
        occurred_at: m.occurred_at,
        actor,
        action: m.action,
        subject_user_id: m.subject_user_id,
        ip: m.ip,
        user_agent: m.user_agent,
        request_id: m.request_id,
        details: serde_json::from_str(&m.details).unwrap_or(serde_json::Value::Null),
    }
}

fn is_unique_violation(e: &sea_orm::DbErr) -> bool {
    matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_)))
}

impl Store {
    // ---- users and emails ------------------------------------------------------------------

    /// Records a sign-up awaiting proof of its email address. Nothing is reserved: usernames
    /// and addresses stay free until someone verifies.
    pub async fn create_pending_signup(
        &self,
        p: NewPendingSignup<'_>,
    ) -> Result<PendingSignup, Error> {
        let now = Utc::now();
        let m = pending_signups::ActiveModel {
            id: Set(new_id()),
            email: Set(p.email.trim().to_owned()),
            email_key: Set(key(p.email)),
            username: Set(p.username.to_owned()),
            username_key: Set(key(p.username)),
            name: Set(p.name.to_owned()),
            kind: Set(p.kind.to_owned()),
            team_name: Set(p.team_name.map(str::to_owned)),
            plan: Set(p.plan.to_owned()),
            password_hash: Set(p.password_hash.to_owned()),
            existing_user_id: Set(p.existing_user_id.map(str::to_owned)),
            nonce_hash: Set(p.nonce_hash.to_owned()),
            code_hash: Set(p.code_hash.to_owned()),
            attempts: Set(0),
            sends: Set(1),
            created_at: Set(now),
            last_sent_at: Set(now),
            code_expires_at: Set(now + Ord::min(p.code_ttl, p.lifetime)),
            expires_at: Set(now + p.lifetime),
            consumed_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(pending(m))
    }

    /// The live (unconsumed, unexpired) pending sign-up a browser nonce belongs to.
    pub async fn pending_signup_by_nonce(
        &self,
        nonce_hash: &str,
    ) -> Result<Option<PendingSignup>, Error> {
        Ok(pending_signups::Entity::find()
            .filter(pending_signups::Column::NonceHash.eq(nonce_hash))
            .filter(pending_signups::Column::ConsumedAt.is_null())
            .filter(pending_signups::Column::ExpiresAt.gt(Utc::now()))
            .one(&self.db)
            .await?
            .map(pending))
    }

    /// Counts one guess against a pending sign-up's code, atomically. False when the code is
    /// used up (consumed, expired or at `max_attempts`): the guess must not be checked.
    pub async fn count_pending_attempt(&self, id: &str, max_attempts: i32) -> Result<bool, Error> {
        let res = pending_signups::Entity::update_many()
            .col_expr(
                pending_signups::Column::Attempts,
                Expr::col(pending_signups::Column::Attempts).add(1),
            )
            .filter(pending_signups::Column::Id.eq(id))
            .filter(pending_signups::Column::ConsumedAt.is_null())
            .filter(pending_signups::Column::Attempts.lt(max_attempts))
            .filter(pending_signups::Column::CodeExpiresAt.gt(Utc::now()))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Replaces a pending sign-up's code (resend), resetting its attempts. The new code works
    /// for `code_ttl`, never past the sign-up's own expiry. False when the sign-up is gone, a
    /// code was sent within `cooldown`, or it has had `max_sends` codes: the old code then
    /// keeps working.
    pub async fn reissue_pending_code(
        &self,
        id: &str,
        code_hash: &str,
        code_ttl: Duration,
        cooldown: Duration,
        max_sends: i32,
    ) -> Result<bool, Error> {
        let now = Utc::now();
        let Some(row) = pending_signups::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        else {
            return Ok(false);
        };
        let code_expires = Ord::min(now + code_ttl, row.expires_at);
        let res = pending_signups::Entity::update_many()
            .col_expr(pending_signups::Column::CodeHash, Expr::value(code_hash))
            .col_expr(pending_signups::Column::Attempts, Expr::value(0))
            .col_expr(
                pending_signups::Column::Sends,
                Expr::col(pending_signups::Column::Sends).add(1),
            )
            .col_expr(pending_signups::Column::LastSentAt, Expr::value(now))
            .col_expr(
                pending_signups::Column::CodeExpiresAt,
                Expr::value(code_expires),
            )
            .filter(pending_signups::Column::Id.eq(id))
            .filter(pending_signups::Column::ConsumedAt.is_null())
            .filter(pending_signups::Column::ExpiresAt.gt(now))
            .filter(pending_signups::Column::LastSentAt.lte(now - cooldown))
            .filter(pending_signups::Column::Sends.lt(max_sends))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Turns a proven sign-up into an account, atomically: the pending row is consumed and the
    /// verified user, email and password are created (and, for a Pro sign-up, the Pro waitlist
    /// joined), or nothing happens. Fails with [`Error::UsernameTaken`] / [`Error::EmailTaken`]
    /// when someone else verified first, and [`Error::PendingGone`] when this sign-up was already
    /// used or can never complete.
    pub async fn complete_pending_signup(&self, id: &str) -> Result<(User, Email), Error> {
        let now = Utc::now();
        let txn = self.db.begin().await?;
        // Write first: on SQLite a deferred transaction that reads before writing can fail with
        // SQLITE_BUSY_SNAPSHOT when another verification commits in between; one that starts
        // with a write takes the write lock up front (waiting out the busy timeout instead).
        let consumed = pending_signups::Entity::update_many()
            .col_expr(pending_signups::Column::ConsumedAt, Expr::value(now))
            .filter(pending_signups::Column::Id.eq(id))
            .filter(pending_signups::Column::ConsumedAt.is_null())
            .filter(pending_signups::Column::ExistingUserId.is_null())
            .exec(&txn)
            .await?;
        if consumed.rows_affected != 1 {
            return Err(Error::PendingGone);
        }
        let row = pending_signups::Entity::find_by_id(id.to_owned())
            .one(&txn)
            .await?
            .ok_or(Error::PendingGone)?;
        let u = users::ActiveModel {
            id: Set(new_id()),
            username: Set(row.username.clone()),
            username_key: Set(row.username_key.clone()),
            name: Set(row.name.clone()),
            kind: Set(row.kind.clone()),
            pending_team_name: Set(row.team_name.clone()),
            // Everyone starts on Free; choosing Pro, which hasn't opened, puts you on its list.
            plan: Set("free".to_owned()),
            security_stamp: Set(new_stamp()),
            created_at: Set(now),
            verified_at: Set(Some(now)),
            disabled_at: Set(None),
        }
        .insert(&txn)
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                Error::UsernameTaken
            } else {
                e.into()
            }
        })?;
        let e = emails::ActiveModel {
            id: Set(new_id()),
            user_id: Set(u.id.clone()),
            address: Set(row.email.clone()),
            address_key: Set(row.email_key.clone()),
            is_primary: Set(true),
            verified_at: Set(Some(now)),
            created_at: Set(now),
        }
        .insert(&txn)
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                Error::EmailTaken
            } else {
                e.into()
            }
        })?;
        password_credentials::ActiveModel {
            user_id: Set(u.id.clone()),
            hash: Set(row.password_hash.clone()),
            updated_at: Set(now),
        }
        .insert(&txn)
        .await?;
        if row.plan == "pro" {
            waitlist_entries::Entity::insert(waitlist_entries::ActiveModel {
                id: Set(new_id()),
                email_key: Set(row.email_key.clone()),
                plan: Set(row.plan.clone()),
                created_at: Set(now),
            })
            .on_conflict_do_nothing_on([waitlist_entries::Column::EmailKey])
            .exec(&txn)
            .await?;
        }
        txn.commit().await?;
        Ok((user(u), email(e)))
    }

    /// Deletes pending sign-ups that expired or were used. Returns how many.
    pub async fn delete_stale_pending_signups(&self) -> Result<u64, Error> {
        let now = Utc::now();
        Ok(pending_signups::Entity::delete_many()
            .filter(
                Condition::any()
                    .add(pending_signups::Column::ExpiresAt.lte(now))
                    .add(pending_signups::Column::ConsumedAt.is_not_null()),
            )
            .exec(&self.db)
            .await?
            .rows_affected)
    }

    /// A new security stamp for the account (after a password change). Returns it.
    pub async fn rotate_security_stamp(&self, user_id: &str) -> Result<String, Error> {
        let stamp = new_stamp();
        users::Entity::update_many()
            .col_expr(users::Column::SecurityStamp, Expr::value(stamp.clone()))
            .filter(users::Column::Id.eq(user_id))
            .exec(&self.db)
            .await?;
        Ok(stamp)
    }

    pub async fn username_exists(&self, username: &str) -> Result<bool, Error> {
        Ok(users::Entity::find()
            .filter(users::Column::UsernameKey.eq(key(username)))
            .count(&self.db)
            .await?
            > 0)
    }

    pub async fn user_by_id(&self, id: &str) -> Result<Option<User>, Error> {
        Ok(users::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(user))
    }

    /// The user an email address belongs to, with that email.
    pub async fn user_by_email(&self, address: &str) -> Result<Option<(User, Email)>, Error> {
        let Some(e) = emails::Entity::find()
            .filter(emails::Column::AddressKey.eq(key(address)))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let u = users::Entity::find_by_id(e.user_id.clone())
            .one(&self.db)
            .await?;
        Ok(u.map(|u| (user(u), email(e))))
    }

    /// Disables (or re-enables) an account: a disabled account cannot sign in, and its tokens
    /// and device sessions stop working.
    pub async fn set_user_disabled(&self, user_id: &str, disabled: bool) -> Result<(), Error> {
        users::Entity::update_many()
            .col_expr(
                users::Column::DisabledAt,
                Expr::value(disabled.then(Utc::now)),
            )
            .filter(users::Column::Id.eq(user_id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Looks a user up by username only (case-insensitive). Anything addressed by a public name
    /// (profiles, repository owners) must use this, never [`Store::user_by_login`], which also
    /// matches email addresses and would let a caller probe for registered ones.
    pub async fn user_by_username(&self, username: &str) -> Result<Option<User>, Error> {
        // Usernames are ASCII: folding only ASCII case keeps Unicode look-alikes from
        // resolving to someone else's name.
        if !username.is_ascii() {
            return Ok(None);
        }
        Ok(users::Entity::find()
            .filter(users::Column::UsernameKey.eq(username.trim().to_ascii_lowercase()))
            .one(&self.db)
            .await?
            .map(user))
    }

    /// Looks a user up by username or by email address (sign-in only).
    pub async fn user_by_login(&self, username_or_email: &str) -> Result<Option<User>, Error> {
        if username_or_email.contains('@') {
            return Ok(self.user_by_email(username_or_email).await?.map(|(u, _)| u));
        }
        self.user_by_username(username_or_email).await
    }

    pub async fn emails_of(&self, user_id: &str) -> Result<Vec<Email>, Error> {
        Ok(emails::Entity::find()
            .filter(emails::Column::UserId.eq(user_id))
            .order_by_desc(emails::Column::IsPrimary)
            .order_by_asc(emails::Column::CreatedAt)
            .all(&self.db)
            .await?
            .into_iter()
            .map(email)
            .collect())
    }

    // ---- passwords -------------------------------------------------------------------------

    pub async fn password_hash(&self, user_id: &str) -> Result<Option<String>, Error> {
        Ok(password_credentials::Entity::find_by_id(user_id.to_owned())
            .one(&self.db)
            .await?
            .map(|p| p.hash))
    }

    pub async fn set_password_hash(&self, user_id: &str, hash: &str) -> Result<(), Error> {
        let now = Utc::now();
        let updated = password_credentials::Entity::update_many()
            .col_expr(password_credentials::Column::Hash, Expr::value(hash))
            .col_expr(password_credentials::Column::UpdatedAt, Expr::value(now))
            .filter(password_credentials::Column::UserId.eq(user_id))
            .exec(&self.db)
            .await?;
        if updated.rows_affected == 0 {
            password_credentials::ActiveModel {
                user_id: Set(user_id.to_owned()),
                hash: Set(hash.to_owned()),
                updated_at: Set(now),
            }
            .insert(&self.db)
            .await?;
        }
        Ok(())
    }

    // ---- password resets -------------------------------------------------------------------

    pub async fn create_password_reset(
        &self,
        user_id: &str,
        token_hash: &str,
        ttl: Duration,
        ip: Option<&str>,
    ) -> Result<(), Error> {
        let now = Utc::now();
        password_resets::ActiveModel {
            id: Set(new_id()),
            user_id: Set(user_id.to_owned()),
            token_hash: Set(token_hash.to_owned()),
            requested_ip: Set(ip.map(str::to_owned)),
            created_at: Set(now),
            expires_at: Set(now + ttl),
            used_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(())
    }

    /// Whose account a live (unused, unexpired) reset token belongs to, without using it up.
    pub async fn password_reset_owner(&self, token_hash: &str) -> Result<Option<String>, Error> {
        Ok(password_resets::Entity::find()
            .filter(password_resets::Column::TokenHash.eq(token_hash))
            .filter(password_resets::Column::UsedAt.is_null())
            .filter(password_resets::Column::ExpiresAt.gt(Utc::now()))
            .one(&self.db)
            .await?
            .map(|r| r.user_id))
    }

    /// Claims a reset token: succeeds once, only before it expires. Returns the user id.
    /// The conditional update makes two concurrent claims of one token impossible.
    pub async fn claim_password_reset(&self, token_hash: &str) -> Result<Option<String>, Error> {
        let now = Utc::now();
        let Some(row) = password_resets::Entity::find()
            .filter(password_resets::Column::TokenHash.eq(token_hash))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let res = password_resets::Entity::update_many()
            .col_expr(password_resets::Column::UsedAt, Expr::value(now))
            .filter(password_resets::Column::Id.eq(row.id))
            .filter(password_resets::Column::UsedAt.is_null())
            .filter(password_resets::Column::ExpiresAt.gt(now))
            .exec(&self.db)
            .await?;
        Ok((res.rows_affected == 1).then_some(row.user_id))
    }

    /// Retires every unused reset link of a user (after a successful reset, the others must
    /// stop working). Returns how many.
    pub async fn retire_password_resets(&self, user_id: &str) -> Result<u64, Error> {
        Ok(password_resets::Entity::update_many()
            .col_expr(password_resets::Column::UsedAt, Expr::value(Utc::now()))
            .filter(password_resets::Column::UserId.eq(user_id))
            .filter(password_resets::Column::UsedAt.is_null())
            .exec(&self.db)
            .await?
            .rows_affected)
    }

    // ---- sessions --------------------------------------------------------------------------

    pub async fn create_session(&self, s: NewSession<'_>) -> Result<Session, Error> {
        let now = Utc::now();
        let m = sessions::ActiveModel {
            id: Set(new_id()),
            user_id: Set(s.user_id.to_owned()),
            token_hash: Set(s.token_hash.to_owned()),
            method: Set(s.method.as_str().to_owned()),
            name: Set(s.name.chars().take(200).collect()),
            ip: Set(s.ip.map(str::to_owned)),
            user_agent: Set(s.user_agent.map(|u| u.chars().take(400).collect())),
            remember: Set(s.remember),
            created_at: Set(now),
            last_used_at: Set(now),
            expires_at: Set(now + s.ttl),
            revoked_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(session(m))
    }

    /// The live session a token belongs to, with its user. Expired, revoked and disabled-user
    /// sessions are not found.
    pub async fn session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<(Session, User)>, Error> {
        let now = Utc::now();
        let Some(s) = sessions::Entity::find()
            .filter(sessions::Column::TokenHash.eq(token_hash))
            .filter(sessions::Column::RevokedAt.is_null())
            .filter(sessions::Column::ExpiresAt.gt(now))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let Some(u) = users::Entity::find_by_id(s.user_id.clone())
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        if u.disabled_at.is_some() {
            return Ok(None);
        }
        Ok(Some((session(s), user(u))))
    }

    /// Records use of a session. Browser sessions ("keep me logged in" off) slide: each use
    /// pushes expiry out to `idle_ttl` from now, up to `max_ttl` after creation.
    pub async fn touch_session(
        &self,
        s: &Session,
        idle_ttl: Duration,
        max_ttl: Duration,
    ) -> Result<(), Error> {
        let now = Utc::now();
        if now - s.last_used_at < Duration::seconds(60) {
            return Ok(());
        }
        let mut q = sessions::Entity::update_many()
            .col_expr(sessions::Column::LastUsedAt, Expr::value(now));
        if !s.remember {
            let expires = Ord::min(now + idle_ttl, s.created_at + max_ttl);
            q = q.col_expr(sessions::Column::ExpiresAt, Expr::value(expires));
        }
        q.filter(sessions::Column::Id.eq(s.id.clone()))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    pub async fn revoke_session(&self, id: &str) -> Result<(), Error> {
        sessions::Entity::update_many()
            .col_expr(sessions::Column::RevokedAt, Expr::value(Utc::now()))
            .filter(sessions::Column::Id.eq(id))
            .filter(sessions::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Revokes every live session of a user, except `keep` if given. Returns how many.
    pub async fn revoke_sessions(&self, user_id: &str, keep: Option<&str>) -> Result<u64, Error> {
        let mut q = sessions::Entity::update_many()
            .col_expr(sessions::Column::RevokedAt, Expr::value(Utc::now()))
            .filter(sessions::Column::UserId.eq(user_id))
            .filter(sessions::Column::RevokedAt.is_null());
        if let Some(keep) = keep {
            q = q.filter(sessions::Column::Id.ne(keep));
        }
        Ok(q.exec(&self.db).await?.rows_affected)
    }

    pub async fn live_sessions(&self, user_id: &str) -> Result<Vec<Session>, Error> {
        Ok(sessions::Entity::find()
            .filter(sessions::Column::UserId.eq(user_id))
            .filter(sessions::Column::RevokedAt.is_null())
            .filter(sessions::Column::ExpiresAt.gt(Utc::now()))
            .order_by_desc(sessions::Column::LastUsedAt)
            .all(&self.db)
            .await?
            .into_iter()
            .map(session)
            .collect())
    }

    // ---- audit -----------------------------------------------------------------------------

    /// Appends one audit event. There is no update or delete, apart from retention.
    pub async fn record_audit(&self, e: NewAuditEvent<'_>) -> Result<(), Error> {
        let (kind, actor_id) = match &e.actor {
            Actor::User { id } => ("user", Some(id.clone())),
            Actor::Anonymous => ("anonymous", None),
            Actor::System => ("system", None),
        };
        audit_events::ActiveModel {
            id: Set(new_id()),
            occurred_at: Set(Utc::now()),
            actor_kind: Set(kind.to_owned()),
            actor_id: Set(actor_id),
            action: Set(e.action.to_owned()),
            subject_user_id: Set(e.subject_user_id.map(str::to_owned)),
            org_id: Set(None),
            ip: Set(e.ip.map(str::to_owned)),
            user_agent: Set(e.user_agent.map(|u| u.chars().take(400).collect())),
            request_id: Set(e.request_id.to_owned()),
            details: Set(e.details.to_string()),
        }
        .insert(&self.db)
        .await?;
        Ok(())
    }

    /// Events about one account, newest first. `before` is the id of the last event of the
    /// previous page (ids are ULIDs, so they sort by time).
    pub async fn audit_for_user(
        &self,
        user_id: &str,
        before: Option<&str>,
        limit: u64,
    ) -> Result<Vec<AuditEvent>, Error> {
        let mut cond = Condition::any()
            .add(audit_events::Column::SubjectUserId.eq(user_id))
            .add(
                Condition::all()
                    .add(audit_events::Column::ActorKind.eq("user"))
                    .add(audit_events::Column::ActorId.eq(user_id)),
            );
        if let Some(before) = before {
            cond = Condition::all()
                .add(cond)
                .add(audit_events::Column::Id.lt(before));
        }
        Ok(audit_events::Entity::find()
            .filter(cond)
            .order_by_desc(audit_events::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(audit)
            .collect())
    }

    /// Every audit event carrying a request id (tests and incident lookups).
    pub async fn audit_by_request(&self, request_id: &str) -> Result<Vec<AuditEvent>, Error> {
        Ok(audit_events::Entity::find()
            .filter(audit_events::Column::RequestId.eq(request_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(audit)
            .collect())
    }

    /// Retention: deletes events older than `before`. Returns how many.
    pub async fn delete_audit_before(&self, before: DateTime<Utc>) -> Result<u64, Error> {
        Ok(audit_events::Entity::delete_many()
            .filter(audit_events::Column::OccurredAt.lt(before))
            .exec(&self.db)
            .await?
            .rows_affected)
    }

    // ---- waitlist --------------------------------------------------------------------------

    /// Records interest in a plan (the cloud waitlist). Signing up twice is not an error.
    pub async fn join_waitlist(&self, email: &str, plan: &str) -> Result<(), Error> {
        let res = waitlist_entries::ActiveModel {
            id: Set(new_id()),
            email_key: Set(key(email)),
            plan: Set(plan.to_owned()),
            created_at: Set(Utc::now()),
        }
        .insert(&self.db)
        .await;
        match res {
            Ok(_) => Ok(()),
            Err(e) if is_unique_violation(&e) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn on_waitlist(&self, email: &str) -> Result<bool, Error> {
        Ok(waitlist_entries::Entity::find()
            .filter(waitlist_entries::Column::EmailKey.eq(key(email)))
            .count(&self.db)
            .await?
            > 0)
    }
}
