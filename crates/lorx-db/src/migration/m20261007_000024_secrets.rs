//! Secrets for actions (HAL-1622, HAL-2342): a value per repository or account, sealed with its own
//! data key, the data key sealed with a key-encryption key that never touches the database. The
//! columns hold base64, so the table reads the same on SQLite and Postgres.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Secrets {
    Table,
    Id,
    Scope,
    OwnerId,
    Name,
    Ciphertext,
    Nonce,
    DataKey,
    KekId,
    CreatedAt,
    UpdatedAt,
    UpdatedBy,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Secrets::Table)
                    .col(
                        ColumnDef::new(Secrets::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Secrets::Scope).string_len(16).not_null())
                    .col(ColumnDef::new(Secrets::OwnerId).string_len(26).not_null())
                    .col(ColumnDef::new(Secrets::Name).string_len(64).not_null())
                    .col(ColumnDef::new(Secrets::Ciphertext).text().not_null())
                    .col(ColumnDef::new(Secrets::Nonce).string_len(64).not_null())
                    .col(ColumnDef::new(Secrets::DataKey).text().not_null())
                    .col(ColumnDef::new(Secrets::KekId).string_len(32).not_null())
                    .col(
                        ColumnDef::new(Secrets::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Secrets::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Secrets::UpdatedBy).string_len(26))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("secrets_owner_name")
                    .table(Secrets::Table)
                    .col(Secrets::Scope)
                    .col(Secrets::OwnerId)
                    .col(Secrets::Name)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Secrets::Table).to_owned())
            .await
    }
}
