//! Auto-merge (HAL-1499): a change request armed to merge itself once everything required of it
//! passes, kept on the server so it happens with every client closed.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    AutoMergeMethod,
    AutoMergeDeleteBranch,
    AutoMergeTitle,
    AutoMergeMessage,
    AutoMergeById,
    AutoMergeAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // One column per statement: SQLite adds one at a time.
        for col in [
            ColumnDef::new(ChangeRequests::AutoMergeMethod)
                .string_len(16)
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::AutoMergeDeleteBranch)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
            ColumnDef::new(ChangeRequests::AutoMergeTitle)
                .text()
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::AutoMergeMessage)
                .text()
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::AutoMergeById)
                .string_len(26)
                .null()
                .to_owned(),
            ColumnDef::new(ChangeRequests::AutoMergeAt)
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
            ChangeRequests::AutoMergeAt,
            ChangeRequests::AutoMergeById,
            ChangeRequests::AutoMergeMessage,
            ChangeRequests::AutoMergeTitle,
            ChangeRequests::AutoMergeDeleteBranch,
            ChangeRequests::AutoMergeMethod,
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
