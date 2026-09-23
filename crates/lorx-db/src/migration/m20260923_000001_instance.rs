//! The installation itself: exactly one row naming this Lorx server, created on first start.
//! `/api/v1/health` reads it, so a health check proves the schema is present, not just that a
//! socket answers.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Instance {
    Table,
    Id,
    Singleton,
    CreatedAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Instance::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Instance::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    // Always 1 and unique: a second installation row cannot exist, even when
                    // two servers start against the same database at the same moment.
                    .col(
                        ColumnDef::new(Instance::Singleton)
                            .small_integer()
                            .not_null()
                            .default(1)
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(Instance::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Instance::Table).to_owned())
            .await
    }
}
