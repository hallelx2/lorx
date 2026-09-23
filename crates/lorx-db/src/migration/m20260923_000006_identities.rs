//! Sign-in identities from other providers (HAL-1479: GitHub; SSO in Step 1c).
//!
//! - `identities`: an account's link to a provider's user, unique per provider user.
//! - `oauth_flows`: one sign-in attempt through a provider, from the redirect to the callback.
//!   Found by the hash of its `state`, bound to the browser that started it (by the hash of a
//!   cookie nonce), used once. When the provider's user has no account yet, the same row carries
//!   their profile while they confirm a username, found by the hash of a completion token.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Identities {
    Table,
    Id,
    UserId,
    Provider,
    ProviderUserId,
    Login,
    Email,
    CreatedAt,
    LastUsedAt,
}

#[derive(DeriveIden)]
enum OauthFlows {
    Table,
    Id,
    Provider,
    StateHash,
    BrowserHash,
    Intent,
    UserId,
    SessionId,
    ReturnTo,
    CodeVerifier,
    CreatedAt,
    ExpiresAt,
    UsedAt,
    Profile,
    CompletionHash,
    CompletedAt,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

fn at(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .not_null()
        .to_owned()
}

fn at_opt(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .null()
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Identities::Table)
                    .col(
                        ColumnDef::new(Identities::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Identities::UserId).string_len(26).not_null())
                    .col(
                        ColumnDef::new(Identities::Provider)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Identities::ProviderUserId)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(ColumnDef::new(Identities::Login).string_len(100).not_null())
                    .col(ColumnDef::new(Identities::Email).string_len(254).null())
                    .col(at(Identities::CreatedAt))
                    .col(at_opt(Identities::LastUsedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(Identities::Table, Identities::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("identities_provider_user")
                    .table(Identities::Table)
                    .col(Identities::Provider)
                    .col(Identities::ProviderUserId)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("identities_user")
                    .table(Identities::Table)
                    .col(Identities::UserId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(OauthFlows::Table)
                    .col(
                        ColumnDef::new(OauthFlows::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(OauthFlows::Provider)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(OauthFlows::StateHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(OauthFlows::BrowserHash)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(ColumnDef::new(OauthFlows::Intent).string_len(16).not_null())
                    .col(ColumnDef::new(OauthFlows::UserId).string_len(26).null())
                    .col(ColumnDef::new(OauthFlows::SessionId).string_len(26).null())
                    .col(
                        ColumnDef::new(OauthFlows::ReturnTo)
                            .string_len(512)
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(OauthFlows::CodeVerifier)
                            .string_len(128)
                            .not_null(),
                    )
                    .col(at(OauthFlows::CreatedAt))
                    .col(at(OauthFlows::ExpiresAt))
                    .col(at_opt(OauthFlows::UsedAt))
                    .col(ColumnDef::new(OauthFlows::Profile).text().null())
                    .col(
                        ColumnDef::new(OauthFlows::CompletionHash)
                            .string_len(64)
                            .null()
                            .unique_key(),
                    )
                    .col(at_opt(OauthFlows::CompletedAt))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("oauth_flows_expires")
                    .table(OauthFlows::Table)
                    .col(OauthFlows::ExpiresAt)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(OauthFlows::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Identities::Table).to_owned())
            .await
    }
}
