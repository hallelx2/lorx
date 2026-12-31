//! GitHub App installations, so a person can connect GitHub without typing an installation id.
//!
//! - `github_installations`: where the App is installed, and whether GitHub says that
//!   installation is suspended or removed.
//! - `github_installation_members`: which Lorx users proved, through GitHub, that they
//!   administer a repository in an installation. Only they are shown it.
//! - `github_repo_links.access_lost_at`: set while the App cannot reach the linked
//!   repository. Separate from `enabled`, which is the owner's own pause.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum GithubInstallations {
    Table,
    InstallationId,
    AccountId,
    AccountLogin,
    AccountType,
    SuspendedAt,
    RemovedAt,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum GithubInstallationMembers {
    Table,
    InstallationId,
    UserId,
    ProvenAt,
}

#[derive(DeriveIden)]
enum GithubRepoLinks {
    Table,
    InstallationId,
    AccessLostAt,
}

const LINKS_BY_INSTALLATION: &str = "github_repo_links_installation";

fn at(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .not_null()
        .to_owned()
}

fn maybe_at(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .null()
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// On SQLite too, so an interrupted `migrate-down` can simply be run again.
    fn use_transaction(&self) -> Option<bool> {
        Some(true)
    }

    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(GithubInstallations::Table)
                    .col(
                        ColumnDef::new(GithubInstallations::InstallationId)
                            .big_integer()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubInstallations::AccountId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubInstallations::AccountLogin)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubInstallations::AccountType)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(maybe_at(GithubInstallations::SuspendedAt))
                    .col(maybe_at(GithubInstallations::RemovedAt))
                    .col(at(GithubInstallations::CreatedAt))
                    .col(at(GithubInstallations::UpdatedAt))
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(GithubInstallationMembers::Table)
                    .col(
                        ColumnDef::new(GithubInstallationMembers::InstallationId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubInstallationMembers::UserId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(at(GithubInstallationMembers::ProvenAt))
                    .primary_key(
                        Index::create()
                            .col(GithubInstallationMembers::UserId)
                            .col(GithubInstallationMembers::InstallationId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(
                                GithubInstallationMembers::Table,
                                GithubInstallationMembers::InstallationId,
                            )
                            .to(
                                GithubInstallations::Table,
                                GithubInstallations::InstallationId,
                            )
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(
                                GithubInstallationMembers::Table,
                                GithubInstallationMembers::UserId,
                            )
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(GithubRepoLinks::Table)
                    .add_column(maybe_at(GithubRepoLinks::AccessLostAt))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name(LINKS_BY_INSTALLATION)
                    .table(GithubRepoLinks::Table)
                    .col(GithubRepoLinks::InstallationId)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name(LINKS_BY_INSTALLATION)
                    .table(GithubRepoLinks::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(GithubRepoLinks::Table)
                    .drop_column(GithubRepoLinks::AccessLostAt)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(GithubInstallationMembers::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(GithubInstallations::Table).to_owned())
            .await
    }
}
