//! Results of reading code that never change for a given commit (HAL-1492): the last commit
//! per path of a directory, a tree's language breakdown, a branch's commit count. Keyed by
//! repository, kind and a key that includes the commit id, so an entry is never stale; the
//! hourly sweep removes entries not read for 30 days.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum CodeCache {
    Table,
    RepoId,
    Kind,
    Key,
    Value,
    CreatedAt,
    UsedAt,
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
                    .table(CodeCache::Table)
                    .col(ColumnDef::new(CodeCache::RepoId).string_len(26).not_null())
                    .col(ColumnDef::new(CodeCache::Kind).string_len(32).not_null())
                    .col(ColumnDef::new(CodeCache::Key).string_len(1200).not_null())
                    .col(ColumnDef::new(CodeCache::Value).text().not_null())
                    .col(
                        ColumnDef::new(CodeCache::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CodeCache::UsedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .primary_key(
                        Index::create()
                            .col(CodeCache::RepoId)
                            .col(CodeCache::Kind)
                            .col(CodeCache::Key),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CodeCache::Table, CodeCache::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("code_cache_used")
                    .table(CodeCache::Table)
                    .col(CodeCache::UsedAt)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(CodeCache::Table).to_owned())
            .await
    }
}
