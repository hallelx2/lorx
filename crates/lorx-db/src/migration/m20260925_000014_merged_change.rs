//! What a merge brought into the base (HAL-1499), so it can be reverted whichever way it merged:
//! the diff from `merged_change_base` to `merged_change_tip`. For a merge the server made, the
//! base's tip just before it and the merge's result; for one a push made, the merge base of the
//! head with the base before that push, and the head.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    MergedChangeBase,
    MergedChangeTip,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // One column per statement: SQLite adds one at a time.
        for col in [
            ChangeRequests::MergedChangeBase,
            ChangeRequests::MergedChangeTip,
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(ChangeRequests::Table)
                        .add_column(ColumnDef::new(col).string_len(64).null())
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for col in [
            ChangeRequests::MergedChangeTip,
            ChangeRequests::MergedChangeBase,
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
