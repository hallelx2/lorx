//! Change requests (HAL-1435): Lorx's pull requests, within one repository for now.
//!
//! - `change_requests`: one per request, numbered per repository from 1. The head and base are
//!   branch names; the shas are where they stood at the last revision.
//! - `cr_revisions`: every state of the head the request has had, numbered from 1, so review
//!   comments can be anchored to what they were written against. A revision records the event
//!   that made it (`source`), which makes processing a push twice harmless.
//! - `cr_events`: the timeline (opened, a new revision, retitled, closed, reopened, merged…).

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum ChangeRequests {
    Table,
    Id,
    RepoId,
    Number,
    Title,
    Body,
    AuthorId,
    BaseRef,
    HeadRef,
    State,
    BaseSha,
    HeadSha,
    MergeBaseSha,
    HeadDeleted,
    CreatedAt,
    UpdatedAt,
    ClosedAt,
    MergedAt,
    MergedById,
    MergeSha,
}

#[derive(DeriveIden)]
enum CrRevisions {
    Table,
    Id,
    CrId,
    Number,
    HeadSha,
    BaseSha,
    MergeBaseSha,
    PusherId,
    Forced,
    Source,
    CreatedAt,
}

#[derive(DeriveIden)]
enum CrEvents {
    Table,
    Id,
    CrId,
    Kind,
    ActorId,
    Data,
    CreatedAt,
}

#[derive(DeriveIden)]
enum Repos {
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

fn sha(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col).string_len(64).not_null().to_owned()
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
                    .table(ChangeRequests::Table)
                    .col(ulid(ChangeRequests::Id).primary_key())
                    .col(ulid(ChangeRequests::RepoId))
                    .col(
                        ColumnDef::new(ChangeRequests::Number)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ChangeRequests::Title)
                            .string_len(256)
                            .not_null(),
                    )
                    .col(ColumnDef::new(ChangeRequests::Body).text().not_null())
                    .col(ulid_opt(ChangeRequests::AuthorId))
                    .col(
                        ColumnDef::new(ChangeRequests::BaseRef)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ChangeRequests::HeadRef)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ChangeRequests::State)
                            .string_len(16)
                            .not_null(),
                    )
                    .col(sha(ChangeRequests::BaseSha))
                    .col(sha(ChangeRequests::HeadSha))
                    .col(sha(ChangeRequests::MergeBaseSha))
                    .col(
                        ColumnDef::new(ChangeRequests::HeadDeleted)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(at(ChangeRequests::CreatedAt))
                    .col(at(ChangeRequests::UpdatedAt))
                    .col(at_opt(ChangeRequests::ClosedAt))
                    .col(at_opt(ChangeRequests::MergedAt))
                    .col(ulid_opt(ChangeRequests::MergedById))
                    .col(
                        ColumnDef::new(ChangeRequests::MergeSha)
                            .string_len(64)
                            .null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(ChangeRequests::Table, ChangeRequests::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(ChangeRequests::Table, ChangeRequests::AuthorId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(ChangeRequests::Table, ChangeRequests::MergedById)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("change_requests_repo_number")
                    .table(ChangeRequests::Table)
                    .col(ChangeRequests::RepoId)
                    .col(ChangeRequests::Number)
                    .unique()
                    .to_owned(),
            )
            .await?;
        // One open (or draft) request per head and base: two people opening the same pair at
        // once get one request between them. A partial index, which SQLite and Postgres both
        // have.
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE UNIQUE INDEX change_requests_open_pair ON change_requests \
                 (repo_id, head_ref, base_ref) WHERE state IN ('open', 'draft')",
            )
            .await?;
        // Finding the requests a push to a branch touches.
        manager
            .create_index(
                Index::create()
                    .name("change_requests_repo_head")
                    .table(ChangeRequests::Table)
                    .col(ChangeRequests::RepoId)
                    .col(ChangeRequests::HeadRef)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("change_requests_repo_base")
                    .table(ChangeRequests::Table)
                    .col(ChangeRequests::RepoId)
                    .col(ChangeRequests::BaseRef)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(CrRevisions::Table)
                    .col(ulid(CrRevisions::Id).primary_key())
                    .col(ulid(CrRevisions::CrId))
                    .col(ColumnDef::new(CrRevisions::Number).integer().not_null())
                    .col(sha(CrRevisions::HeadSha))
                    .col(sha(CrRevisions::BaseSha))
                    .col(sha(CrRevisions::MergeBaseSha))
                    .col(ulid_opt(CrRevisions::PusherId))
                    .col(
                        ColumnDef::new(CrRevisions::Forced)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(CrRevisions::Source)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(at(CrRevisions::CreatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrRevisions::Table, CrRevisions::CrId)
                            .to(ChangeRequests::Table, ChangeRequests::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrRevisions::Table, CrRevisions::PusherId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_revisions_cr_number")
                    .table(CrRevisions::Table)
                    .col(CrRevisions::CrId)
                    .col(CrRevisions::Number)
                    .unique()
                    .to_owned(),
            )
            .await?;
        // A push's event makes at most one revision of a request, however often it is handled.
        manager
            .create_index(
                Index::create()
                    .name("cr_revisions_cr_source")
                    .table(CrRevisions::Table)
                    .col(CrRevisions::CrId)
                    .col(CrRevisions::Source)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(CrEvents::Table)
                    .col(ulid(CrEvents::Id).primary_key())
                    .col(ulid(CrEvents::CrId))
                    .col(ColumnDef::new(CrEvents::Kind).string_len(32).not_null())
                    .col(ulid_opt(CrEvents::ActorId))
                    .col(ColumnDef::new(CrEvents::Data).text().not_null())
                    .col(at(CrEvents::CreatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrEvents::Table, CrEvents::CrId)
                            .to(ChangeRequests::Table, ChangeRequests::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .from(CrEvents::Table, CrEvents::ActorId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("cr_events_cr")
                    .table(CrEvents::Table)
                    .col(CrEvents::CrId)
                    .col(CrEvents::CreatedAt)
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for t in [
            CrEvents::Table.into_iden(),
            CrRevisions::Table.into_iden(),
            ChangeRequests::Table.into_iden(),
        ] {
            manager
                .drop_table(Table::drop().table(t).to_owned())
                .await?;
        }
        Ok(())
    }
}
