//! Store why a GitHub delivery failed, and when it may be tried again.
//!
//! A push Lorx cannot start is retried with backoff. After the last try the reason stays
//! on the delivery, without secrets, so the repository's GitHub settings can show it.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum GithubDeliveries {
    Table,
    Error,
    NextAttemptAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(GithubDeliveries::Table)
                    .add_column(ColumnDef::new(GithubDeliveries::Error).text().null())
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(GithubDeliveries::Table)
                    .add_column(
                        ColumnDef::new(GithubDeliveries::NextAttemptAt)
                            .timestamp_with_time_zone()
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
                    .table(GithubDeliveries::Table)
                    .drop_column(GithubDeliveries::NextAttemptAt)
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(GithubDeliveries::Table)
                    .drop_column(GithubDeliveries::Error)
                    .to_owned(),
            )
            .await
    }
}
