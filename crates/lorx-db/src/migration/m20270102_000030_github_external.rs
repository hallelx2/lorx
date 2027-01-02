//! Checks, commit statuses and deployments that other GitHub Apps report on a linked
//! repository, plus the pull request text used to find Linear issue keys.
//!
//! Lorx's own Check Runs stay in `github_check_runs` and are not copied here.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum GithubExternalChecks {
    Table,
    Id,
    RepoId,
    HeadSha,
    Kind,
    ExternalId,
    Name,
    Provider,
    Status,
    Conclusion,
    DetailsUrl,
    HtmlUrl,
    Description,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum GithubDeployments {
    Table,
    Id,
    RepoId,
    HeadSha,
    DeploymentId,
    Environment,
    Provider,
    Status,
    EnvironmentUrl,
    LogUrl,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum GithubPulls {
    Table,
    Id,
    RepoId,
    Number,
    Title,
    Body,
    HeadRef,
    HeadSha,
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
                    .table(GithubExternalChecks::Table)
                    .col(
                        ColumnDef::new(GithubExternalChecks::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::HeadSha)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::Kind)
                            .string_len(16)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::ExternalId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::Name)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::Provider)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::Status)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::Conclusion)
                            .string_len(32)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(GithubExternalChecks::DetailsUrl)
                            .text()
                            .null(),
                    )
                    .col(ColumnDef::new(GithubExternalChecks::HtmlUrl).text().null())
                    .col(
                        ColumnDef::new(GithubExternalChecks::Description)
                            .text()
                            .null(),
                    )
                    .col(at(GithubExternalChecks::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(GithubExternalChecks::Table, GithubExternalChecks::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_external_checks_unique")
                    .table(GithubExternalChecks::Table)
                    .col(GithubExternalChecks::RepoId)
                    .col(GithubExternalChecks::Kind)
                    .col(GithubExternalChecks::ExternalId)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_external_checks_commit")
                    .table(GithubExternalChecks::Table)
                    .col(GithubExternalChecks::RepoId)
                    .col(GithubExternalChecks::HeadSha)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(GithubDeployments::Table)
                    .col(
                        ColumnDef::new(GithubDeployments::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::HeadSha)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::DeploymentId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::Environment)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::Provider)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::Status)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubDeployments::EnvironmentUrl)
                            .text()
                            .null(),
                    )
                    .col(ColumnDef::new(GithubDeployments::LogUrl).text().null())
                    .col(at(GithubDeployments::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(GithubDeployments::Table, GithubDeployments::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_deployments_unique")
                    .table(GithubDeployments::Table)
                    .col(GithubDeployments::RepoId)
                    .col(GithubDeployments::DeploymentId)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_deployments_commit")
                    .table(GithubDeployments::Table)
                    .col(GithubDeployments::RepoId)
                    .col(GithubDeployments::HeadSha)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(GithubPulls::Table)
                    .col(
                        ColumnDef::new(GithubPulls::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubPulls::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(ColumnDef::new(GithubPulls::Number).big_integer().not_null())
                    .col(ColumnDef::new(GithubPulls::Title).text().not_null())
                    .col(ColumnDef::new(GithubPulls::Body).text().not_null())
                    .col(
                        ColumnDef::new(GithubPulls::HeadRef)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPulls::HeadSha)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(at(GithubPulls::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(GithubPulls::Table, GithubPulls::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_pulls_unique")
                    .table(GithubPulls::Table)
                    .col(GithubPulls::RepoId)
                    .col(GithubPulls::Number)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(GithubPulls::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(GithubDeployments::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(GithubExternalChecks::Table).to_owned())
            .await
    }
}
