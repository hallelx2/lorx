//! Leases run out on a timer (HAL-2180): the reaper sleeps until the earliest `lease_until` among
//! running jobs, read through this index, instead of scanning every 10 s.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum RunJobs {
    Table,
    Status,
    LeaseUntil,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_index(
                Index::create()
                    .name("run_jobs_lease")
                    .table(RunJobs::Table)
                    .col(RunJobs::Status)
                    .col(RunJobs::LeaseUntil)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("run_jobs_lease")
                    .table(RunJobs::Table)
                    .to_owned(),
            )
            .await
    }
}
