//! Reading a repository's events after a point (HAL-1495): a live stream that reconnects
//! catches up on its topics' repositories only, not the whole outbox.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Events {
    Table,
    RepoId,
    Seq,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_index(
                Index::create()
                    .name("events_repo_seq")
                    .table(Events::Table)
                    .col(Events::RepoId)
                    .col(Events::Seq)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("events_repo_seq")
                    .table(Events::Table)
                    .to_owned(),
            )
            .await
    }
}
