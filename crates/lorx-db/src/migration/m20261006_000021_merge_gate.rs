//! The merge gate (HAL-1504): a branch rule can require every CI run on a change request's head
//! to pass, and block a merge on review findings at or above a severity (`critical` … `info`;
//! null: the review doesn't block).

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum BranchRules {
    Table,
    RequireChecks,
    ReviewBlockAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // One column per statement: SQLite adds one at a time.
        manager
            .alter_table(
                Table::alter()
                    .table(BranchRules::Table)
                    .add_column(
                        ColumnDef::new(BranchRules::RequireChecks)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(BranchRules::Table)
                    .add_column(ColumnDef::new(BranchRules::ReviewBlockAt).text().null())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for col in [
            BranchRules::ReviewBlockAt.into_iden(),
            BranchRules::RequireChecks.into_iden(),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(BranchRules::Table)
                        .drop_column(col)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
