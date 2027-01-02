//! One GitHub pull request comment per linked pull request, so later pushes edit that
//! comment instead of posting another.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum GithubPrComments {
    Table,
    Id,
    GithubOwner,
    GithubName,
    GithubOwnerKey,
    GithubNameKey,
    PullNumber,
    InstallationId,
    CommentId,
    HeadSha,
    Body,
    UpdatedAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(GithubPrComments::Table)
                    .col(
                        ColumnDef::new(GithubPrComments::Id)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::GithubOwner)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::GithubName)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::GithubOwnerKey)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::GithubNameKey)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::PullNumber)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::InstallationId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::CommentId)
                            .big_integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(GithubPrComments::HeadSha)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(ColumnDef::new(GithubPrComments::Body).text().null())
                    .col(
                        ColumnDef::new(GithubPrComments::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("github_pr_comments_pull")
                    .table(GithubPrComments::Table)
                    .col(GithubPrComments::GithubOwnerKey)
                    .col(GithubPrComments::GithubNameKey)
                    .col(GithubPrComments::PullNumber)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(GithubPrComments::Table).to_owned())
            .await
    }
}
