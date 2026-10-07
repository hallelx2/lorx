//! Which repositories an account's secret reaches (HAL-2364): the ones listed for it, and no
//! others. Before this, an account secret reached every repository of its account, which is safe
//! only while nobody but the owner can write to any of them. Each existing account secret is
//! given every repository its account owns now, so nothing that ran stops running.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum SecretRepos {
    Table,
    SecretId,
    RepoId,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(SecretRepos::Table)
                    .col(
                        ColumnDef::new(SecretRepos::SecretId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(SecretRepos::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .primary_key(
                        Index::create()
                            .col(SecretRepos::SecretId)
                            .col(SecretRepos::RepoId),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("secret_repos_repo")
                    .table(SecretRepos::Table)
                    .col(SecretRepos::RepoId)
                    .to_owned(),
            )
            .await?;
        manager
            .get_connection()
            .execute_unprepared(
                "INSERT INTO secret_repos (secret_id, repo_id) \
                 SELECT s.id, r.id FROM secrets s JOIN repos r ON r.owner_id = s.owner_id \
                 WHERE s.scope = 'account'",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(SecretRepos::Table).to_owned())
            .await
    }
}
