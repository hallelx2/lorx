//! Whether a change request merges cleanly (HAL-1497): worked out whenever its head or base
//! moves, stored with the head and base it was worked out for, so a result for an older pair is
//! never mistaken for the current one.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    Mergeable,
    Conflicts,
    MergeableHead,
    MergeableBase,
    MergeableAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // One column per statement: SQLite adds one at a time.
        for col in [
            ColumnDef::new(ChangeRequests::Mergeable)
                .string_len(16)
                .not_null()
                .default("unknown")
                .to_owned(),
            ColumnDef::new(ChangeRequests::Conflicts)
                .text()
                .not_null()
                .default("[]")
                .to_owned(),
            ColumnDef::new(ChangeRequests::MergeableHead)
                .string_len(64)
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::MergeableBase)
                .string_len(64)
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::MergeableAt)
                .timestamp_with_time_zone()
                .null()
                .to_owned(),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(ChangeRequests::Table)
                        .add_column(col)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for col in [
            ChangeRequests::MergeableAt,
            ChangeRequests::MergeableBase,
            ChangeRequests::MergeableHead,
            ChangeRequests::Conflicts,
            ChangeRequests::Mergeable,
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(ChangeRequests::Table)
                        .drop_column(col)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
