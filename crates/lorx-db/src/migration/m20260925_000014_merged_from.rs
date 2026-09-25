//! Where the base stood just before a change request merged (HAL-1499): what a revert takes the
//! base back to, whichever way it merged.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    MergedFromSha,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(ChangeRequests::Table)
                    .add_column(
                        ColumnDef::new(ChangeRequests::MergedFromSha)
                            .string_len(64)
                            .null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(ChangeRequests::Table)
                    .drop_column(ChangeRequests::MergedFromSha)
                    .to_owned(),
            )
            .await
    }
}
