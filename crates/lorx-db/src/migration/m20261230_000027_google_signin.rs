//! Google sign-in beside GitHub (OIDC nonce on the OAuth flow, and room for Google's `sub`).
//!
//! - `oauth_flows.oidc_nonce`: the OpenID Connect nonce sent to Google, checked against the
//!   ID token. GitHub flows leave it null.
//! - `identities.provider_user_id`: Google documents `sub` as up to 255 ASCII characters.
//!   SQLite does not enforce VARCHAR length; Postgres does, so only Postgres widens the column.

use sea_orm::DatabaseBackend;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum OauthFlows {
    Table,
    OidcNonce,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(OauthFlows::Table)
                    .add_column(ColumnDef::new(OauthFlows::OidcNonce).string_len(128).null())
                    .to_owned(),
            )
            .await?;
        if manager.get_database_backend() == DatabaseBackend::Postgres {
            manager
                .get_connection()
                .execute_unprepared(
                    "ALTER TABLE identities ALTER COLUMN provider_user_id TYPE varchar(255)",
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.get_database_backend() == DatabaseBackend::Postgres {
            manager
                .get_connection()
                .execute_unprepared(
                    "ALTER TABLE identities ALTER COLUMN provider_user_id TYPE varchar(64)",
                )
                .await?;
        }
        manager
            .alter_table(
                Table::alter()
                    .table(OauthFlows::Table)
                    .drop_column(OauthFlows::OidcNonce)
                    .to_owned(),
            )
            .await
    }
}
