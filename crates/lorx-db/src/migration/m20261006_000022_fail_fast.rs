//! Runs fail fast (HAL-2145): the first job to fail ends its run. A workflow with
//! `fail_fast: false` keeps going, and a failure stops only what needs it; the run records which,
//! from its workflow as it was when the run was planned. Runs made before this fail fast from now
//! on too.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Runs {
    Table,
    KeepGoing,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Runs::Table)
                    .add_column(
                        ColumnDef::new(Runs::KeepGoing)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Runs::Table)
                    .drop_column(Runs::KeepGoing)
                    .to_owned(),
            )
            .await
    }
}
