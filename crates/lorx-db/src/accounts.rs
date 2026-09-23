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
        audit_events, email_codes, emails, password_credentials, password_resets, sessions, users,
        waitlist_entries,
    },
    new_id,
};

/// Everything needed to create an account in one transaction.
pub struct NewAccount<'a> {
    pub username: &'a str,
    pub name: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
    /// `personal` or `team`.
    pub kind: &'a str,
    /// For team sign-ups: the organisation to create once organisations exist (Step 1c).
    pub team_name: Option<&'a str>,
    /// `self` or `cloud`.
    pub plan: &'a str,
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

/// A live email code, as the verifier sees it.
pub struct EmailCode {
    pub id: String,
    pub email_id: String,
    pub code_hash: String,
    pub nonce_hash: String,
    pub attempts: i32,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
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
    }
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

    /// Creates an unverified user with a primary email and a password, atomically.
    /// Fails with [`Error::UsernameTaken`] or [`Error::EmailTaken`]; which one is decided by the
    /// unique indexes, so two sign-ups racing for one name cannot both succeed.
    pub async fn create_account(&self, a: NewAccount<'_>) -> Result<(User, Email), Error> {
        let now = Utc::now();
        let txn = self.db.begin().await?;
        let u = users::ActiveModel {
            id: Set(new_id()),
            username: Set(a.username.to_owned()),
            username_key: Set(key(a.username)),
            name: Set(a.name.to_owned()),
            kind: Set(a.kind.to_owned()),
            pending_team_name: Set(a.team_name.map(str::to_owned)),
            plan: Set(a.plan.to_owned()),
            created_at: Set(now),
            verified_at: Set(None),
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
            address: Set(a.email.trim().to_owned()),
            address_key: Set(key(a.email)),
            is_primary: Set(true),
            verified_at: Set(None),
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
            hash: Set(a.password_hash.to_owned()),
            updated_at: Set(now),
        }
        .insert(&txn)
        .await?;
        txn.commit().await?;
        Ok((user(u), email(e)))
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

    /// Looks a user up by username or by email address.
    pub async fn user_by_login(&self, username_or_email: &str) -> Result<Option<User>, Error> {
        if username_or_email.contains('@') {
            return Ok(self.user_by_email(username_or_email).await?.map(|(u, _)| u));
        }
        Ok(users::Entity::find()
            .filter(users::Column::UsernameKey.eq(key(username_or_email)))
            .one(&self.db)
            .await?
            .map(user))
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

    /// Marks the account and the given email as verified.
    pub async fn mark_verified(&self, user_id: &str, email_id: &str) -> Result<(), Error> {
        let now = Utc::now();
        let txn = self.db.begin().await?;
        users::Entity::update_many()
            .col_expr(users::Column::VerifiedAt, Expr::value(now))
            .filter(users::Column::Id.eq(user_id))
            .filter(users::Column::VerifiedAt.is_null())
            .exec(&txn)
            .await?;
        emails::Entity::update_many()
            .col_expr(emails::Column::VerifiedAt, Expr::value(now))
            .filter(emails::Column::Id.eq(email_id))
            .filter(emails::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(())
    }

    /// Deletes an account that never verified its email (everything cascades). Does nothing to
    /// a verified account. Returns whether it deleted.
    pub async fn delete_unverified_user(&self, user_id: &str) -> Result<bool, Error> {
        let res = users::Entity::delete_many()
            .filter(users::Column::Id.eq(user_id))
            .filter(users::Column::VerifiedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Deletes accounts created before `before` that never verified, so abandoned sign-ups do not
    /// hold usernames and addresses. Returns how many.
    pub async fn delete_unverified_before(&self, before: DateTime<Utc>) -> Result<u64, Error> {
        Ok(users::Entity::delete_many()
            .filter(users::Column::VerifiedAt.is_null())
            .filter(users::Column::CreatedAt.lt(before))
            .exec(&self.db)
            .await?
            .rows_affected)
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

    // ---- email codes -----------------------------------------------------------------------

    /// Stores a new code for `purpose`, retiring any earlier live code for the same purpose so
    /// only the latest email works.
    pub async fn issue_email_code(
        &self,
        user_id: &str,
        email_id: &str,
        purpose: &str,
        code_hash: &str,
        nonce_hash: &str,
        ttl: Duration,
    ) -> Result<(), Error> {
        let now = Utc::now();
        let txn = self.db.begin().await?;
        email_codes::Entity::update_many()
            .col_expr(email_codes::Column::ConsumedAt, Expr::value(now))
            .filter(email_codes::Column::UserId.eq(user_id))
            .filter(email_codes::Column::Purpose.eq(purpose))
            .filter(email_codes::Column::ConsumedAt.is_null())
            .exec(&txn)
            .await?;
        email_codes::ActiveModel {
            id: Set(new_id()),
            user_id: Set(user_id.to_owned()),
            email_id: Set(email_id.to_owned()),
            code_hash: Set(code_hash.to_owned()),
            nonce_hash: Set(nonce_hash.to_owned()),
            purpose: Set(purpose.to_owned()),
            attempts: Set(0),
            created_at: Set(now),
            expires_at: Set(now + ttl),
            consumed_at: Set(None),
        }
        .insert(&txn)
        .await?;
        txn.commit().await?;
        Ok(())
    }

    /// The latest code for `purpose` that is unconsumed and unexpired, if any.
    pub async fn live_email_code(
        &self,
        user_id: &str,
        purpose: &str,
    ) -> Result<Option<EmailCode>, Error> {
        Ok(email_codes::Entity::find()
            .filter(email_codes::Column::UserId.eq(user_id))
            .filter(email_codes::Column::Purpose.eq(purpose))
            .filter(email_codes::Column::ConsumedAt.is_null())
            .filter(email_codes::Column::ExpiresAt.gt(Utc::now()))
            .order_by_desc(email_codes::Column::CreatedAt)
            .one(&self.db)
            .await?
            .map(|m| EmailCode {
                id: m.id,
                email_id: m.email_id,
                code_hash: m.code_hash,
                nonce_hash: m.nonce_hash,
                attempts: m.attempts,
                created_at: m.created_at,
                expires_at: m.expires_at,
            }))
    }

    /// When the latest code for `purpose` was sent (resend cooldown).
    pub async fn last_email_code_at(
        &self,
        user_id: &str,
        purpose: &str,
    ) -> Result<Option<DateTime<Utc>>, Error> {
        Ok(email_codes::Entity::find()
            .filter(email_codes::Column::UserId.eq(user_id))
            .filter(email_codes::Column::Purpose.eq(purpose))
            .order_by_desc(email_codes::Column::CreatedAt)
            .one(&self.db)
            .await?
            .map(|m| m.created_at))
    }

    /// Counts one guess against a code, atomically. Returns false when the code was already
    /// used up (consumed, expired or at `max_attempts`), so the guess must not be checked.
    pub async fn count_code_attempt(
        &self,
        code_id: &str,
        max_attempts: i32,
    ) -> Result<bool, Error> {
        let res = email_codes::Entity::update_many()
            .col_expr(
                email_codes::Column::Attempts,
                Expr::col(email_codes::Column::Attempts).add(1),
            )
            .filter(email_codes::Column::Id.eq(code_id))
            .filter(email_codes::Column::ConsumedAt.is_null())
            .filter(email_codes::Column::Attempts.lt(max_attempts))
            .filter(email_codes::Column::ExpiresAt.gt(Utc::now()))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Marks a code used. Returns false if another request consumed it first.
    pub async fn consume_email_code(&self, code_id: &str) -> Result<bool, Error> {
        let res = email_codes::Entity::update_many()
            .col_expr(email_codes::Column::ConsumedAt, Expr::value(Utc::now()))
            .filter(email_codes::Column::Id.eq(code_id))
            .filter(email_codes::Column::ConsumedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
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
