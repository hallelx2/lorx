//! Sign-in identities from other providers, and the short-lived state of one sign-in through a
//! provider (see the `m20260923_000006_identities` migration).

use chrono::{DateTime, Duration, Utc};
use lorx_core::{Email, User};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, SqlErr, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Store,
    entity::{emails, identities, oauth_flows, password_credentials, users},
    new_id,
};

/// An account's link to a provider's user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Identity {
    pub id: String,
    pub user_id: String,
    /// `github` or `google`
    pub provider: String,
    pub provider_user_id: String,
    /// The provider's username, when the link was made or last used.
    pub login: String,
    pub email: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

fn identity(m: identities::Model) -> Identity {
    Identity {
        id: m.id,
        user_id: m.user_id,
        provider: m.provider,
        provider_user_id: m.provider_user_id,
        login: m.login,
        email: m.email,
        created_at: m.created_at,
        last_used_at: m.last_used_at,
    }
}

/// What a provider says about its user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderProfile {
    pub provider_user_id: String,
    pub login: String,
    pub name: String,
    /// The primary email, only if the provider says it is verified.
    pub verified_email: Option<String>,
}

/// Why a sign-in through a provider was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowIntent {
    /// Sign in (or sign up).
    SignIn,
    /// Link the provider to the signed-in account.
    Link,
    /// Prove it's you, for a step-up (accounts without a password).
    StepUp,
    /// Install the GitHub App and come back.
    Install,
}

impl FlowIntent {
    pub fn as_str(self) -> &'static str {
        match self {
            FlowIntent::SignIn => "signin",
            FlowIntent::Link => "link",
            FlowIntent::StepUp => "step_up",
            FlowIntent::Install => "install",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "link" => FlowIntent::Link,
            "step_up" => FlowIntent::StepUp,
            "install" => FlowIntent::Install,
            _ => FlowIntent::SignIn,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OAuthFlow {
    pub id: String,
    pub provider: String,
    pub intent: FlowIntent,
    pub user_id: Option<String>,
    pub session_id: Option<String>,
    pub return_to: String,
    pub code_verifier: String,
    /// OpenID Connect nonce, when the provider uses one (Google).
    pub oidc_nonce: Option<String>,
    pub profile: Option<ProviderProfile>,
}

fn flow(m: oauth_flows::Model) -> OAuthFlow {
    OAuthFlow {
        id: m.id,
        provider: m.provider,
        intent: FlowIntent::parse(&m.intent),
        user_id: m.user_id,
        session_id: m.session_id,
        return_to: m.return_to,
        code_verifier: m.code_verifier,
        oidc_nonce: m.oidc_nonce,
        profile: m.profile.and_then(|p| serde_json::from_str(&p).ok()),
    }
}

pub struct NewOAuthFlow<'a> {
    pub provider: &'a str,
    pub state_hash: &'a str,
    pub browser_hash: &'a str,
    pub intent: FlowIntent,
    pub user_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub return_to: &'a str,
    pub code_verifier: &'a str,
    pub oidc_nonce: Option<&'a str>,
    pub ttl: Duration,
}

fn unique(e: &sea_orm::DbErr) -> bool {
    matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_)))
}

impl Store {
    // ---- flows -----------------------------------------------------------------------------

    pub async fn create_oauth_flow(&self, f: NewOAuthFlow<'_>) -> Result<(), Error> {
        let now = Utc::now();
        oauth_flows::ActiveModel {
            id: Set(new_id()),
            provider: Set(f.provider.to_owned()),
            state_hash: Set(f.state_hash.to_owned()),
            browser_hash: Set(f.browser_hash.to_owned()),
            intent: Set(f.intent.as_str().to_owned()),
            user_id: Set(f.user_id.map(str::to_owned)),
            session_id: Set(f.session_id.map(str::to_owned)),
            return_to: Set(f.return_to.chars().take(512).collect()),
            code_verifier: Set(f.code_verifier.to_owned()),
            oidc_nonce: Set(f.oidc_nonce.map(str::to_owned)),
            created_at: Set(now),
            expires_at: Set(now + f.ttl),
            used_at: Set(None),
            profile: Set(None),
            completion_hash: Set(None),
            completed_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(())
    }

    /// Claims the flow a provider callback names: only once, only before it expires, and only
    /// from the browser that started it. `None` otherwise (a replayed, forged or stale state).
    pub async fn claim_oauth_flow(
        &self,
        provider: &str,
        state_hash: &str,
        browser_hash: &str,
    ) -> Result<Option<OAuthFlow>, Error> {
        let now = Utc::now();
        let claimed = oauth_flows::Entity::update_many()
            .col_expr(oauth_flows::Column::UsedAt, Expr::value(now))
            .filter(oauth_flows::Column::Provider.eq(provider))
            .filter(oauth_flows::Column::StateHash.eq(state_hash))
            .filter(oauth_flows::Column::BrowserHash.eq(browser_hash))
            .filter(oauth_flows::Column::UsedAt.is_null())
            .filter(oauth_flows::Column::ExpiresAt.gt(now))
            .exec(&self.db)
            .await?;
        if claimed.rows_affected != 1 {
            return Ok(None);
        }
        Ok(oauth_flows::Entity::find()
            .filter(oauth_flows::Column::StateHash.eq(state_hash))
            .one(&self.db)
            .await?
            .map(flow))
    }

    /// Keeps a new provider user's profile on the flow while they confirm a username, found
    /// later by `completion_hash` (from the same browser), for `ttl`.
    pub async fn hold_profile(
        &self,
        flow_id: &str,
        profile: &ProviderProfile,
        completion_hash: &str,
        ttl: Duration,
    ) -> Result<(), Error> {
        oauth_flows::Entity::update_many()
            .col_expr(
                oauth_flows::Column::Profile,
                Expr::value(serde_json::to_string(profile).expect("profile serialises")),
            )
            .col_expr(
                oauth_flows::Column::CompletionHash,
                Expr::value(completion_hash),
            )
            .col_expr(
                oauth_flows::Column::ExpiresAt,
                Expr::value(Utc::now() + ttl),
            )
            .filter(oauth_flows::Column::Id.eq(flow_id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// A held profile awaiting a username, by its completion token, from the browser that
    /// started the flow.
    pub async fn held_profile(
        &self,
        provider: &str,
        completion_hash: &str,
        browser_hash: &str,
    ) -> Result<Option<OAuthFlow>, Error> {
        Ok(oauth_flows::Entity::find()
            .filter(oauth_flows::Column::Provider.eq(provider))
            .filter(oauth_flows::Column::CompletionHash.eq(completion_hash))
            .filter(oauth_flows::Column::BrowserHash.eq(browser_hash))
            .filter(oauth_flows::Column::CompletedAt.is_null())
            .filter(oauth_flows::Column::ExpiresAt.gt(Utc::now()))
            .one(&self.db)
            .await?
            .map(flow))
    }

    pub async fn delete_old_oauth_flows(&self) -> Result<u64, Error> {
        Ok(oauth_flows::Entity::delete_many()
            .filter(oauth_flows::Column::ExpiresAt.lte(Utc::now() - Duration::days(1)))
            .exec(&self.db)
            .await?
            .rows_affected)
    }

    // ---- identities ------------------------------------------------------------------------

    pub async fn identity_by_provider_user(
        &self,
        provider: &str,
        provider_user_id: &str,
    ) -> Result<Option<Identity>, Error> {
        Ok(identities::Entity::find()
            .filter(identities::Column::Provider.eq(provider))
            .filter(identities::Column::ProviderUserId.eq(provider_user_id))
            .one(&self.db)
            .await?
            .map(identity))
    }

    pub async fn identities_of(&self, user_id: &str) -> Result<Vec<Identity>, Error> {
        Ok(identities::Entity::find()
            .filter(identities::Column::UserId.eq(user_id))
            .order_by_asc(identities::Column::CreatedAt)
            .all(&self.db)
            .await?
            .into_iter()
            .map(identity)
            .collect())
    }

    /// Links a provider user to an account. Fails with [`Error::IdentityTaken`] if that
    /// provider user is linked to any account already.
    pub async fn link_identity(
        &self,
        user_id: &str,
        provider: &str,
        p: &ProviderProfile,
    ) -> Result<Identity, Error> {
        let now = Utc::now();
        identities::ActiveModel {
            id: Set(new_id()),
            user_id: Set(user_id.to_owned()),
            provider: Set(provider.to_owned()),
            provider_user_id: Set(p.provider_user_id.clone()),
            login: Set(p.login.chars().take(100).collect()),
            email: Set(p.verified_email.clone()),
            created_at: Set(now),
            last_used_at: Set(Some(now)),
        }
        .insert(&self.db)
        .await
        .map(identity)
        .map_err(|e| {
            if unique(&e) {
                Error::IdentityTaken
            } else {
                e.into()
            }
        })
    }

    /// Records a sign-in through an identity (and the provider's current login).
    pub async fn touch_identity(&self, id: &str, login: &str) -> Result<(), Error> {
        identities::Entity::update_many()
            .col_expr(identities::Column::LastUsedAt, Expr::value(Utc::now()))
            .col_expr(
                identities::Column::Login,
                Expr::value(login.chars().take(100).collect::<String>()),
            )
            .filter(identities::Column::Id.eq(id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Unlinks an identity from its account, unless it is the account's last way to sign in
    /// (no password and no other identity): [`Error::LastSignInMethod`]. False if the account
    /// has no such identity.
    pub async fn unlink_identity(&self, user_id: &str, identity_id: &str) -> Result<bool, Error> {
        let txn = self.begin_write().await?;
        // Two unlinks at once must not each see the other's identity still there and both
        // succeed: lock the account's row (Postgres), and delete before counting what is left
        // (the first write takes SQLite's write lock).
        if self.backend() == crate::Backend::Postgres {
            users::Entity::find_by_id(user_id.to_owned())
                .lock_exclusive()
                .one(&txn)
                .await?;
        }
        let deleted = identities::Entity::delete_many()
            .filter(identities::Column::Id.eq(identity_id))
            .filter(identities::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        if deleted.rows_affected == 0 {
            return Ok(false);
        }
        let has_password = password_credentials::Entity::find_by_id(user_id.to_owned())
            .one(&txn)
            .await?
            .is_some();
        let left = identities::Entity::find()
            .filter(identities::Column::UserId.eq(user_id))
            .count(&txn)
            .await?;
        if !has_password && left == 0 {
            // Dropping the transaction rolls the delete back.
            return Err(Error::LastSignInMethod);
        }
        txn.commit().await?;
        Ok(true)
    }

    /// Creates an account from a provider user, atomically: the user (verified, no password),
    /// its email (verified by the provider) and the identity. Fails with
    /// [`Error::UsernameTaken`], [`Error::EmailTaken`] or [`Error::IdentityTaken`], and marks
    /// the flow completed so its token works once.
    pub async fn create_user_from_provider(
        &self,
        flow_id: &str,
        provider: &str,
        p: &ProviderProfile,
        username: &str,
        name: &str,
    ) -> Result<(User, Email), Error> {
        let now = Utc::now();
        let email_address = p.verified_email.clone().ok_or(Error::PendingGone)?;
        let txn = self.begin_write().await?;
        let completed = oauth_flows::Entity::update_many()
            .col_expr(oauth_flows::Column::CompletedAt, Expr::value(now))
            .filter(oauth_flows::Column::Id.eq(flow_id))
            .filter(oauth_flows::Column::CompletedAt.is_null())
            .exec(&txn)
            .await?;
        if completed.rows_affected != 1 {
            return Err(Error::PendingGone);
        }
        let u = users::ActiveModel {
            id: Set(new_id()),
            username: Set(username.to_owned()),
            username_key: Set(username.to_ascii_lowercase()),
            name: Set(name.to_owned()),
            kind: Set("personal".into()),
            pending_team_name: Set(None),
            plan: Set("free".into()),
            security_stamp: Set(crate::accounts::new_stamp()),
            created_at: Set(now),
            verified_at: Set(Some(now)),
            disabled_at: Set(None),
        }
        .insert(&txn)
        .await
        .map_err(|e| {
            if unique(&e) {
                Error::UsernameTaken
            } else {
                e.into()
            }
        })?;
        let e = emails::ActiveModel {
            id: Set(new_id()),
            user_id: Set(u.id.clone()),
            address: Set(email_address.clone()),
            address_key: Set(crate::accounts::key(&email_address)),
            is_primary: Set(true),
            verified_at: Set(Some(now)),
            created_at: Set(now),
        }
        .insert(&txn)
        .await
        .map_err(|e| {
            if unique(&e) {
                Error::EmailTaken
            } else {
                e.into()
            }
        })?;
        identities::ActiveModel {
            id: Set(new_id()),
            user_id: Set(u.id.clone()),
            provider: Set(provider.to_owned()),
            provider_user_id: Set(p.provider_user_id.clone()),
            login: Set(p.login.chars().take(100).collect()),
            email: Set(Some(email_address)),
            created_at: Set(now),
            last_used_at: Set(Some(now)),
        }
        .insert(&txn)
        .await
        .map_err(|e| {
            if unique(&e) {
                Error::IdentityTaken
            } else {
                e.into()
            }
        })?;
        txn.commit().await?;
        Ok((
            crate::accounts::user_model(u),
            crate::accounts::email_model(e),
        ))
    }
}
