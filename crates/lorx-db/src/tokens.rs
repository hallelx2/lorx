//! Access tokens: stored as a SHA-256 of the secret, never the secret itself.

use chrono::{DateTime, Duration, Utc};
use lorx_core::{Permissions, RepoScope, Token, TokenKind};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, sea_query::Expr,
};

use crate::{Error, Store, entity::tokens, new_id};

pub struct NewToken<'a> {
    pub user_id: &'a str,
    pub kind: TokenKind,
    pub name: &'a str,
    pub secret_hash: &'a str,
    pub last4: &'a str,
    pub repo_scope: &'a RepoScope,
    pub permissions: Permissions,
    pub ttl: Duration,
    pub max_lifetime: Duration,
    /// For an access token: its device session.
    pub session_id: Option<&'a str>,
}

fn token(m: tokens::Model) -> Token {
    let repo_scope = match (m.scope_kind.as_str(), m.scope_id) {
        ("repo", Some(id)) => RepoScope::Repo(id),
        ("org", Some(id)) => RepoScope::Org(id),
        _ => RepoScope::AllMine,
    };
    Token {
        id: m.id,
        user_id: m.user_id,
        kind: TokenKind::parse(&m.kind).unwrap_or(TokenKind::Pat),
        name: m.name,
        last4: m.last4,
        repo_scope,
        // An unreadable permission set grants nothing.
        permissions: serde_json::from_str(&m.permissions).unwrap_or_default(),
        created_at: m.created_at,
        expires_at: m.expires_at,
        max_expires_at: m.max_expires_at,
        last_used_at: m.last_used_at,
        last_used_ip: m.last_used_ip,
        revoked_at: m.revoked_at,
        session_id: m.session_id,
    }
}

impl Store {
    pub async fn create_token(&self, t: NewToken<'_>) -> Result<Token, Error> {
        let now = Utc::now();
        let (scope_kind, scope_id) = match t.repo_scope {
            RepoScope::AllMine => ("all_mine", None),
            RepoScope::Repo(id) => ("repo", Some(id.clone())),
            RepoScope::Org(id) => ("org", Some(id.clone())),
        };
        let max = now + t.max_lifetime;
        let m = tokens::ActiveModel {
            id: Set(new_id()),
            user_id: Set(t.user_id.to_owned()),
            kind: Set(t.kind.as_str().to_owned()),
            name: Set(t.name.to_owned()),
            secret_hash: Set(t.secret_hash.to_owned()),
            last4: Set(t.last4.to_owned()),
            scope_kind: Set(scope_kind.to_owned()),
            scope_id: Set(scope_id),
            permissions: Set(serde_json::to_string(&t.permissions).expect("permissions serialise")),
            created_at: Set(now),
            expires_at: Set(Ord::min(now + t.ttl, max)),
            max_expires_at: Set(max),
            last_used_at: Set(None),
            last_used_ip: Set(None),
            revoked_at: Set(None),
            session_id: Set(t.session_id.map(str::to_owned)),
        }
        .insert(&self.db)
        .await?;
        Ok(token(m))
    }

    /// A token by the hash of its secret, live or not (callers decide what to do with a revoked
    /// or expired one).
    pub async fn token_by_hash(&self, secret_hash: &str) -> Result<Option<Token>, Error> {
        Ok(tokens::Entity::find()
            .filter(tokens::Column::SecretHash.eq(secret_hash))
            .one(&self.db)
            .await?
            .map(token))
    }

    /// A token of any kind by id, live or not.
    pub async fn token_by_id(&self, id: &str) -> Result<Option<Token>, Error> {
        Ok(tokens::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(token))
    }

    /// One of `user_id`'s personal access tokens.
    pub async fn token_of(&self, user_id: &str, id: &str) -> Result<Option<Token>, Error> {
        Ok(tokens::Entity::find_by_id(id.to_owned())
            .filter(tokens::Column::UserId.eq(user_id))
            .filter(tokens::Column::Kind.eq(TokenKind::Pat.as_str()))
            .one(&self.db)
            .await?
            .map(token))
    }

    /// Every personal access token of `user_id`, newest first (device access tokens belong to
    /// their sessions and are not listed).
    pub async fn tokens_of(&self, user_id: &str) -> Result<Vec<Token>, Error> {
        Ok(tokens::Entity::find()
            .filter(tokens::Column::UserId.eq(user_id))
            .filter(tokens::Column::Kind.eq(TokenKind::Pat.as_str()))
            .order_by_desc(tokens::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(token)
            .collect())
    }

    /// Records a use, at most once a minute per token (the conditional update makes the
    /// once-a-minute rule hold under concurrency, and keeps hot tokens from writing on every
    /// request).
    pub async fn touch_token(&self, id: &str, ip: Option<&str>) -> Result<(), Error> {
        let now = Utc::now();
        tokens::Entity::update_many()
            .col_expr(tokens::Column::LastUsedAt, Expr::value(now))
            .col_expr(
                tokens::Column::LastUsedIp,
                Expr::value(ip.map(str::to_owned)),
            )
            .filter(tokens::Column::Id.eq(id))
            .filter(
                sea_orm::Condition::any()
                    .add(tokens::Column::LastUsedAt.is_null())
                    .add(tokens::Column::LastUsedAt.lt(now - Duration::seconds(60))),
            )
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Extends a live token to `new_expiry` (callers cap it at `max_expires_at`). False when
    /// the token is revoked or has expired.
    pub async fn renew_token(&self, id: &str, new_expiry: DateTime<Utc>) -> Result<bool, Error> {
        let now = Utc::now();
        let res = tokens::Entity::update_many()
            .col_expr(tokens::Column::ExpiresAt, Expr::value(new_expiry))
            .filter(tokens::Column::Id.eq(id))
            .filter(tokens::Column::RevokedAt.is_null())
            .filter(tokens::Column::ExpiresAt.gt(now))
            .filter(tokens::Column::MaxExpiresAt.gte(new_expiry))
            // Never shortens: of two concurrent renewals, the later expiry stands.
            .filter(tokens::Column::ExpiresAt.lt(new_expiry))
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Revokes a live token. False if it was already revoked.
    pub async fn revoke_token(&self, id: &str) -> Result<bool, Error> {
        let res = tokens::Entity::update_many()
            .col_expr(tokens::Column::RevokedAt, Expr::value(Utc::now()))
            .filter(tokens::Column::Id.eq(id))
            .filter(tokens::Column::RevokedAt.is_null())
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }

    /// Removes a token that is revoked or expired (a live one must be revoked first).
    pub async fn delete_dead_token(&self, id: &str) -> Result<bool, Error> {
        let now = Utc::now();
        let res = tokens::Entity::delete_many()
            .filter(tokens::Column::Id.eq(id))
            .filter(
                sea_orm::Condition::any()
                    .add(tokens::Column::RevokedAt.is_not_null())
                    .add(tokens::Column::ExpiresAt.lte(now)),
            )
            .exec(&self.db)
            .await?;
        Ok(res.rows_affected == 1)
    }
}
