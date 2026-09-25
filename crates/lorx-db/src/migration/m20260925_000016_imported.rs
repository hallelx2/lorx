//! Change requests, comments and reviews imported from another forge (HAL-1594): where each came
//! from (its URL there, unique, so importing again updates instead of duplicating) and who wrote
//! it there (`github:<login>`: those people have no account here).

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    RepoId,
    ImportedFrom,
    ImportedAuthor,
}

#[derive(DeriveIden)]
enum CrComments {
    Table,
    CrId,
    ImportedFrom,
    ImportedAuthor,
}

#[derive(DeriveIden)]
enum CrReviews {
    Table,
    CrId,
    ImportedFrom,
    ImportedAuthor,
}

async fn add(
    manager: &SchemaManager<'_>,
    table: impl IntoIden,
    col: impl IntoIden,
) -> Result<(), DbErr> {
    manager
        .alter_table(
            Table::alter()
                .table(table)
                .add_column(ColumnDef::new(col).text().null())
                .to_owned(),
        )
        .await
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // One column per statement: SQLite adds one at a time.
        add(manager, ChangeRequests::Table, ChangeRequests::ImportedFrom).await?;
        add(
            manager,
            ChangeRequests::Table,
            ChangeRequests::ImportedAuthor,
        )
        .await?;
        add(manager, CrComments::Table, CrComments::ImportedFrom).await?;
        add(manager, CrComments::Table, CrComments::ImportedAuthor).await?;
        add(manager, CrReviews::Table, CrReviews::ImportedFrom).await?;
        add(manager, CrReviews::Table, CrReviews::ImportedAuthor).await?;
        // NULLs are distinct in unique indexes on both backends: only imported rows are held to one
        // per source.
        manager
            .create_index(
                Index::create()
                    .name("change_requests_repo_imported_from")
                    .table(ChangeRequests::Table)
                    .col(ChangeRequests::RepoId)
                    .col(ChangeRequests::ImportedFrom)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_comments_cr_imported_from")
                    .table(CrComments::Table)
                    .col(CrComments::CrId)
                    .col(CrComments::ImportedFrom)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_reviews_cr_imported_from")
                    .table(CrReviews::Table)
                    .col(CrReviews::CrId)
                    .col(CrReviews::ImportedFrom)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in [
            "cr_reviews_cr_imported_from",
            "cr_comments_cr_imported_from",
            "change_requests_repo_imported_from",
        ] {
            manager
                .drop_index(Index::drop().name(name).to_owned())
                .await?;
        }
        for (t, c) in [
            (
                ChangeRequests::Table.into_iden(),
                ChangeRequests::ImportedAuthor.into_iden(),
            ),
            (
                ChangeRequests::Table.into_iden(),
                ChangeRequests::ImportedFrom.into_iden(),
            ),
            (
                CrComments::Table.into_iden(),
                CrComments::ImportedAuthor.into_iden(),
            ),
            (
                CrComments::Table.into_iden(),
                CrComments::ImportedFrom.into_iden(),
            ),
            (
                CrReviews::Table.into_iden(),
                CrReviews::ImportedAuthor.into_iden(),
            ),
            (
                CrReviews::Table.into_iden(),
                CrReviews::ImportedFrom.into_iden(),
            ),
        ] {
            manager
                .alter_table(Table::alter().table(t).drop_column(c).to_owned())
                .await?;
        }
        Ok(())
    }
}
