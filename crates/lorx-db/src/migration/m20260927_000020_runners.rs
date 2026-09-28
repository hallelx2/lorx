//! Runners (HAL-1612): machines that lease jobs and run them. One registers by trading a
//! one-time registration token (an hour to use it) for its own credential; both are kept only
//! as SHA-256. A runner belongs to an account (any repository it owns) or to one repository.
//! A leased job carries a job token: read access to its repository's code for as long as the
//! job runs, and nothing else.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum RunnerRegistrations {
    Table,
    Id,
    TokenHash,
    OwnerId,
    RepoId,
    CreatedBy,
    CreatedAt,
    ExpiresAt,
    UsedAt,
}

#[derive(DeriveIden)]
enum Runners {
    Table,
    Id,
    OwnerId,
    RepoId,
    Name,
    Labels,
    CredentialHash,
    Os,
    Arch,
    Version,
    Draining,
    CreatedAt,
    LastSeenAt,
}

#[derive(DeriveIden)]
enum RunJobs {
    Table,
    JobTokenHash,
    LogLines,
    LogBytes,
    LogTruncated,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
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
                    .table(RunnerRegistrations::Table)
                    .col(
                        ColumnDef::new(RunnerRegistrations::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(RunnerRegistrations::TokenHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(RunnerRegistrations::OwnerId)
                            .string_len(26)
                            .not_null(),
                    )
                    // Set for a repository's runner; absent for an account's.
                    .col(
                        ColumnDef::new(RunnerRegistrations::RepoId)
                            .string_len(26)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(RunnerRegistrations::CreatedBy)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(ts(RunnerRegistrations::CreatedAt).not_null())
                    .col(ts(RunnerRegistrations::ExpiresAt).not_null())
                    .col(ts(RunnerRegistrations::UsedAt).null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(RunnerRegistrations::Table, RunnerRegistrations::OwnerId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(RunnerRegistrations::Table, RunnerRegistrations::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(Runners::Table)
                    .col(
                        ColumnDef::new(Runners::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Runners::OwnerId).string_len(26).not_null())
                    .col(ColumnDef::new(Runners::RepoId).string_len(26).null())
                    .col(ColumnDef::new(Runners::Name).string_len(100).not_null())
                    // JSON: the labels it offers; a job it takes asks for a subset.
                    .col(ColumnDef::new(Runners::Labels).text().not_null())
                    .col(
                        ColumnDef::new(Runners::CredentialHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(ColumnDef::new(Runners::Os).string_len(32).not_null())
                    .col(ColumnDef::new(Runners::Arch).string_len(32).not_null())
                    .col(ColumnDef::new(Runners::Version).string_len(64).not_null())
                    // Finishing what it holds and taking nothing new.
                    .col(ColumnDef::new(Runners::Draining).boolean().not_null())
                    .col(ts(Runners::CreatedAt).not_null())
                    .col(ts(Runners::LastSeenAt).null())
                    .foreign_key(
                        ForeignKey::create()
                            .from(Runners::Table, Runners::OwnerId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(Runners::Table, Runners::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("runners_owner")
                    .table(Runners::Table)
                    .col(Runners::OwnerId)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(RunJobs::Table)
                    .add_column(ColumnDef::new(RunJobs::JobTokenHash).string_len(64).null())
                    .to_owned(),
            )
            .await?;
        // What the current attempt has logged, against the caps (SQLite adds one column at a
        // time).
        for col in [
            ColumnDef::new(RunJobs::LogLines)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(RunJobs::LogBytes)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(RunJobs::LogTruncated)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
        ] {
            let mut col = col;
            manager
                .alter_table(
                    Table::alter()
                        .table(RunJobs::Table)
                        .add_column(&mut col)
                        .to_owned(),
                )
                .await?;
        }
        manager
            .create_index(
                Index::create()
                    .name("run_jobs_job_token")
                    .table(RunJobs::Table)
                    .col(RunJobs::JobTokenHash)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("run_jobs_job_token")
                    .table(RunJobs::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(RunJobs::Table)
                    .drop_column(RunJobs::JobTokenHash)
                    .to_owned(),
            )
            .await?;
        for col in [RunJobs::LogLines, RunJobs::LogBytes, RunJobs::LogTruncated] {
            manager
                .alter_table(
                    Table::alter()
                        .table(RunJobs::Table)
                        .drop_column(col)
                        .to_owned(),
                )
                .await?;
        }
        for t in [
            Runners::Table.into_iden(),
            RunnerRegistrations::Table.into_iden(),
        ] {
            manager
                .drop_table(Table::drop().table(t).to_owned())
                .await?;
        }
        Ok(())
    }
}
