//! Runs of `.lorx/ci.yml` on the server (HAL-1611): a run per trigger (a push, or by hand), its
//! jobs as the planner made them, each leased to a runner for a while and requeued when the
//! lease runs out, and the lines each job printed.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Runs {
    Table,
    Id,
    RepoId,
    Number,
    Workflow,
    Trigger,
    TriggerDetail,
    ActorId,
    CommitSha,
    Branch,
    Status,
    Attempt,
    Problems,
    CreatedAt,
    StartedAt,
    FinishedAt,
}

#[derive(DeriveIden)]
enum RunJobs {
    Table,
    Id,
    RunId,
    Key,
    Job,
    Level,
    Position,
    Needs,
    Spec,
    Labels,
    Status,
    RunnerId,
    LeaseUntil,
    Attempt,
    Result,
    CreatedAt,
    QueuedAt,
    StartedAt,
    FinishedAt,
}

#[derive(DeriveIden)]
enum RunLogLines {
    Table,
    JobId,
    Seq,
    Line,
    At,
}

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
}

fn ts(c: impl IntoIden) -> ColumnDef {
    ColumnDef::new(c).timestamp_with_time_zone().to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Runs::Table)
                    .col(
                        ColumnDef::new(Runs::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Runs::RepoId).string_len(26).not_null())
                    .col(ColumnDef::new(Runs::Number).big_integer().not_null())
                    .col(ColumnDef::new(Runs::Workflow).string_len(200).not_null())
                    // push | manual | schedule | change_request
                    .col(ColumnDef::new(Runs::Trigger).string_len(32).not_null())
                    // JSON: what set it off (the push's before/after, the jobs asked for, ...).
                    .col(ColumnDef::new(Runs::TriggerDetail).text().not_null())
                    .col(ColumnDef::new(Runs::ActorId).string_len(26).null())
                    .col(ColumnDef::new(Runs::CommitSha).string_len(64).not_null())
                    .col(ColumnDef::new(Runs::Branch).text().null())
                    // queued | running | passed | failed | cancelled | error
                    .col(ColumnDef::new(Runs::Status).string_len(16).not_null())
                    .col(ColumnDef::new(Runs::Attempt).integer().not_null())
                    // JSON: the workflow's problems, for a run that could not be planned.
                    .col(ColumnDef::new(Runs::Problems).text().not_null())
                    .col(ts(Runs::CreatedAt).not_null())
                    .col(ts(Runs::StartedAt).null())
                    .col(ts(Runs::FinishedAt).null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(Runs::Table, Runs::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("runs_repo_number")
                    .table(Runs::Table)
                    .col(Runs::RepoId)
                    .col(Runs::Number)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("runs_repo_commit")
                    .table(Runs::Table)
                    .col(Runs::RepoId)
                    .col(Runs::CommitSha)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(RunJobs::Table)
                    .col(
                        ColumnDef::new(RunJobs::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(RunJobs::RunId).string_len(26).not_null())
                    // The instance id: `test (os=linux)`.
                    .col(ColumnDef::new(RunJobs::Key).text().not_null())
                    .col(ColumnDef::new(RunJobs::Job).string_len(100).not_null())
                    .col(ColumnDef::new(RunJobs::Level).integer().not_null())
                    // Its place in the plan, so a run's jobs list in the order planned.
                    .col(ColumnDef::new(RunJobs::Position).integer().not_null())
                    // JSON: the keys of the jobs it waits for.
                    .col(ColumnDef::new(RunJobs::Needs).text().not_null())
                    // JSON: everything a runner needs to run it (steps, env, image, timeout...).
                    .col(ColumnDef::new(RunJobs::Spec).text().not_null())
                    // JSON: labels a runner must have to take it.
                    .col(ColumnDef::new(RunJobs::Labels).text().not_null())
                    // waiting | queued | running | passed | cached | failed | cancelled | not_run
                    .col(ColumnDef::new(RunJobs::Status).string_len(16).not_null())
                    .col(ColumnDef::new(RunJobs::RunnerId).string_len(26).null())
                    .col(ts(RunJobs::LeaseUntil).null())
                    .col(ColumnDef::new(RunJobs::Attempt).integer().not_null())
                    // JSON: the steps' outcomes, and why it failed or was not run.
                    .col(ColumnDef::new(RunJobs::Result).text().not_null())
                    .col(ts(RunJobs::CreatedAt).not_null())
                    .col(ts(RunJobs::QueuedAt).null())
                    .col(ts(RunJobs::StartedAt).null())
                    .col(ts(RunJobs::FinishedAt).null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(RunJobs::Table, RunJobs::RunId)
                            .to(Runs::Table, Runs::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("run_jobs_run")
                    .table(RunJobs::Table)
                    .col(RunJobs::RunId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("run_jobs_status")
                    .table(RunJobs::Table)
                    .col(RunJobs::Status)
                    .col(RunJobs::QueuedAt)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(RunLogLines::Table)
                    .col(ColumnDef::new(RunLogLines::JobId).string_len(26).not_null())
                    .col(ColumnDef::new(RunLogLines::Seq).big_integer().not_null())
                    .col(ColumnDef::new(RunLogLines::Line).text().not_null())
                    .col(ts(RunLogLines::At).not_null())
                    .primary_key(
                        Index::create()
                            .col(RunLogLines::JobId)
                            .col(RunLogLines::Seq),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(RunLogLines::Table, RunLogLines::JobId)
                            .to(RunJobs::Table, RunJobs::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for t in [
            RunLogLines::Table.into_iden(),
            RunJobs::Table.into_iden(),
            Runs::Table.into_iden(),
        ] {
            manager
                .drop_table(Table::drop().table(t).to_owned())
                .await?;
        }
        Ok(())
    }
}
