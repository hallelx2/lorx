//! Comments and reviews on change requests (HAL-1436).
//!
//! - `cr_comments`: threads. A thread's first comment has no `thread_id`; replies name it.
//!   A first comment may be anchored to lines of a file in a revision (`revision`, `path`,
//!   `side`, `line`, `end_line`), where it was written: its place in later revisions is worked
//!   out when it is read, never stored, so it cannot go stale. Resolving is on the thread's
//!   first comment. A deleted comment keeps its row (`deleted_at`), so a thread keeps its shape.
//! - `cr_reviews`: verdicts (`approve`, `request_changes`, `comment`) with a body, for the
//!   revision they were given on.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum CrComments {
    Table,
    Id,
    CrId,
    ThreadId,
    AuthorId,
    Body,
    ReviewId,
    Revision,
    Path,
    Side,
    Line,
    EndLine,
    ResolvedAt,
    ResolvedById,
    EditedAt,
    DeletedAt,
    CreatedAt,
}

#[derive(DeriveIden)]
enum CrReviews {
    Table,
    Id,
    CrId,
    AuthorId,
    Verdict,
    Body,
    Revision,
    HeadSha,
    CreatedAt,
}

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

fn ulid(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col).string_len(26).not_null().to_owned()
}

fn ulid_opt(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col).string_len(26).null().to_owned()
}

fn at(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .not_null()
        .to_owned()
}

fn at_opt(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .timestamp_with_time_zone()
        .null()
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(CrReviews::Table)
                    .col(ulid(CrReviews::Id).primary_key())
                    .col(ulid(CrReviews::CrId))
                    .col(ulid_opt(CrReviews::AuthorId))
                    .col(ColumnDef::new(CrReviews::Verdict).string_len(16).not_null())
                    .col(ColumnDef::new(CrReviews::Body).text().not_null())
                    .col(ColumnDef::new(CrReviews::Revision).integer().not_null())
                    .col(ColumnDef::new(CrReviews::HeadSha).string_len(64).not_null())
                    .col(at(CrReviews::CreatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrReviews::Table, CrReviews::CrId)
                            .to(ChangeRequests::Table, ChangeRequests::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrReviews::Table, CrReviews::AuthorId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_reviews_cr")
                    .table(CrReviews::Table)
                    .col(CrReviews::CrId)
                    .col(CrReviews::CreatedAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(CrComments::Table)
                    .col(ulid(CrComments::Id).primary_key())
                    .col(ulid(CrComments::CrId))
                    .col(ulid_opt(CrComments::ThreadId))
                    .col(ulid_opt(CrComments::AuthorId))
                    .col(ColumnDef::new(CrComments::Body).text().not_null())
                    .col(ulid_opt(CrComments::ReviewId))
                    .col(ColumnDef::new(CrComments::Revision).integer().null())
                    .col(ColumnDef::new(CrComments::Path).string_len(4096).null())
                    .col(ColumnDef::new(CrComments::Side).string_len(8).null())
                    .col(ColumnDef::new(CrComments::Line).integer().null())
                    .col(ColumnDef::new(CrComments::EndLine).integer().null())
                    .col(at_opt(CrComments::ResolvedAt))
                    .col(ulid_opt(CrComments::ResolvedById))
                    .col(at_opt(CrComments::EditedAt))
                    .col(at_opt(CrComments::DeletedAt))
                    .col(at(CrComments::CreatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrComments::Table, CrComments::CrId)
                            .to(ChangeRequests::Table, ChangeRequests::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrComments::Table, CrComments::ThreadId)
                            .to(CrComments::Table, CrComments::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrComments::Table, CrComments::ReviewId)
                            .to(CrReviews::Table, CrReviews::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrComments::Table, CrComments::AuthorId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrComments::Table, CrComments::ResolvedById)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_comments_cr")
                    .table(CrComments::Table)
                    .col(CrComments::CrId)
                    .col(CrComments::CreatedAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_comments_thread")
                    .table(CrComments::Table)
                    .col(CrComments::ThreadId)
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(CrComments::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(CrReviews::Table).to_owned())
            .await?;
        Ok(())
    }
}
