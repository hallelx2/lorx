//! Who wrote what, and when (HAL-1597): every commit on each repository's default branch, with
//! its author's email and date, for contribution calendars, top repositories and activity.
//! `repo_scans` records how far each repository has been read, so a push adds only its new
//! commits. Attribution to accounts happens when reading (by verified email), so an email
//! verified later picks up its history.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum CommitIndex {
    Table,
    RepoId,
    Sha,
    AuthorName,
    AuthorEmailKey,
    AuthoredAt,
    AuthoredDay,
    Summary,
}

#[derive(DeriveIden)]
enum RepoScans {
    Table,
    RepoId,
    Branch,
    Head,
    Commits,
    ScannedAt,
}

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(CommitIndex::Table)
                    .col(
                        ColumnDef::new(CommitIndex::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(ColumnDef::new(CommitIndex::Sha).string_len(64).not_null())
                    .col(ColumnDef::new(CommitIndex::AuthorName).text().not_null())
                    .col(
                        ColumnDef::new(CommitIndex::AuthorEmailKey)
                            .string_len(320)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CommitIndex::AuthoredAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    // The author's own calendar day (in the commit's timezone): YYYY-MM-DD.
                    .col(
                        ColumnDef::new(CommitIndex::AuthoredDay)
                            .string_len(10)
                            .not_null(),
                    )
                    .col(ColumnDef::new(CommitIndex::Summary).text().not_null())
                    .primary_key(
                        Index::create()
                            .col(CommitIndex::RepoId)
                            .col(CommitIndex::Sha),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CommitIndex::Table, CommitIndex::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("commit_index_author")
                    .table(CommitIndex::Table)
                    .col(CommitIndex::AuthorEmailKey)
                    .col(CommitIndex::AuthoredAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(RepoScans::Table)
                    .col(
                        ColumnDef::new(RepoScans::RepoId)
                            .string_len(26)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(RepoScans::Branch).text().not_null())
                    .col(ColumnDef::new(RepoScans::Head).string_len(64).not_null())
                    .col(ColumnDef::new(RepoScans::Commits).big_integer().not_null())
                    .col(
                        ColumnDef::new(RepoScans::ScannedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(RepoScans::Table, RepoScans::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(RepoScans::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(CommitIndex::Table).to_owned())
            .await
    }
}
