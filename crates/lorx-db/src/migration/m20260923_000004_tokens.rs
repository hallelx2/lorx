//! Access tokens (HAL-1481): personal access tokens now; the device flow's access tokens
//! (HAL-1480), agent and SCIM tokens (Step 1c) and runner registration tokens (Step 5) add
//! their kinds later. Only the SHA-256 of a secret is stored, plus its last four characters.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Tokens {
    Table,
    Id,
    UserId,
    Kind,
    Name,
    SecretHash,
    Last4,
    ScopeKind,
    ScopeId,
    Permissions,
    CreatedAt,
    ExpiresAt,
    MaxExpiresAt,
    LastUsedAt,
    LastUsedIp,
    RevokedAt,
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
                    .table(Tokens::Table)
                    .col(
                        ColumnDef::new(Tokens::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Tokens::UserId).string_len(26).not_null())
                    .col(ColumnDef::new(Tokens::Kind).string_len(16).not_null())
                    .col(ColumnDef::new(Tokens::Name).string_len(100).not_null())
                    .col(
                        ColumnDef::new(Tokens::SecretHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(ColumnDef::new(Tokens::Last4).string_len(4).not_null())
                    .col(ColumnDef::new(Tokens::ScopeKind).string_len(16).not_null())
                    .col(ColumnDef::new(Tokens::ScopeId).string_len(26).null())
                    .col(ColumnDef::new(Tokens::Permissions).text().not_null())
                    .col(at(Tokens::CreatedAt))
                    .col(at(Tokens::ExpiresAt))
                    .col(at(Tokens::MaxExpiresAt))
                    .col(at_opt(Tokens::LastUsedAt))
                    .col(ColumnDef::new(Tokens::LastUsedIp).string_len(64).null())
                    .col(at_opt(Tokens::RevokedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(Tokens::Table, Tokens::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("tokens_user")
                    .table(Tokens::Table)
                    .col(Tokens::UserId)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Tokens::Table).to_owned())
            .await
    }
}
