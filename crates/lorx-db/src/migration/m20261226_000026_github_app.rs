//! Linking a Lorx repository to a GitHub repository so a GitHub App can run Lorx CI on
//! GitHub pushes and pull requests, and report Check Runs back.
//!
//! - `github_repo_links`: one GitHub repository per Lorx repository (`owner/name`,
//!   `installation_id`, `enabled`). Cascades when the Lorx repository is purged.
//! - `github_deliveries`: webhook deliveries keyed by `X-GitHub-Delivery`, so a retry is
//!   not handled twice, and a failed one can be tried again.
//! - `github_check_runs`: the GitHub Check Run created for a Lorx run, including the
//!   GitHub repository it was created on, so later status changes update the same check.
//!   Cascades when the run is deleted.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Runs {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum GithubRepoLinks {
    Table,
    Id,
    RepoId,
    GithubOwner,
    GithubName,
    GithubOwnerKey,
    GithubNameKey,
    InstallationId,
    Enabled,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum GithubDeliveries {
    Table,
    Id,
    Event,
    Payload,
    Status,
    Attempts,
    ReceivedAt,
    ProcessedAt,
}

#[derive(DeriveIden)]
enum GithubCheckRuns {
    Table,
    RunId,
    CheckRunId,
    GithubOwner,
    GithubName,
    InstallationId,
    HeadSha,
    Name,
    Status,
    Conclusion,
    UpdatedAt,
}

fn at(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .not_null()
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(GithubRepoLinks::Table)
                    .col(
                        ColumnDef::new(GithubRepoLinks::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::GithubOwner)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::GithubName)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::GithubOwnerKey)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::GithubNameKey)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::InstallationId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubRepoLinks::Enabled)
                            .boolean()
                            .not_null(),
                    )
                    .col(at(GithubRepoLinks::CreatedAt))
                    .col(at(GithubRepoLinks::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(GithubRepoLinks::Table, GithubRepoLinks::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_repo_links_repo")
                    .table(GithubRepoLinks::Table)
                    .col(GithubRepoLinks::RepoId)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_repo_links_github")
                    .table(GithubRepoLinks::Table)
                    .col(GithubRepoLinks::GithubOwnerKey)
                    .col(GithubRepoLinks::GithubNameKey)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(GithubDeliveries::Table)
                    .col(
                        ColumnDef::new(GithubDeliveries::Id)
                            .string_len(64)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubDeliveries::Event)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(ColumnDef::new(GithubDeliveries::Payload).text().not_null())
                    .col(
                        ColumnDef::new(GithubDeliveries::Status)
                            .string_len(16)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeliveries::Attempts)
                            .integer()
                            .not_null(),
                    )
                    .col(at(GithubDeliveries::ReceivedAt))
                    .col(
                        ColumnDef::new(GithubDeliveries::ProcessedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_deliveries_status")
                    .table(GithubDeliveries::Table)
                    .col(GithubDeliveries::Status)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(GithubCheckRuns::Table)
                    .col(
                        ColumnDef::new(GithubCheckRuns::RunId)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::CheckRunId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::GithubOwner)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::GithubName)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::InstallationId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::HeadSha)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(ColumnDef::new(GithubCheckRuns::Name).text().not_null())
                    .col(
                        ColumnDef::new(GithubCheckRuns::Status)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubCheckRuns::Conclusion)
                            .string_len(32)
                            .null(),
                    )
                    .col(at(GithubCheckRuns::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(GithubCheckRuns::Table, GithubCheckRuns::RunId)
                            .to(Runs::Table, Runs::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(GithubCheckRuns::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(GithubDeliveries::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(GithubRepoLinks::Table).to_owned())
            .await?;
        Ok(())
    }
}
