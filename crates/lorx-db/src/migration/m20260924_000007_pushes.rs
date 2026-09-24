//! What pushes did, and what they may do (HAL-1491, HAL-1434).
//!
//! - `branch_rules`: per repository, which branches refuse force-pushes, deletion or direct
//!   pushes. Step 4 adds required reviews and checks to the same rows.
//! - `ref_updates`: every ref a push changed or tried to: written `pending` when the
//!   pre-receive hook accepts it, `applied` once git has moved the ref (post-receive, or the
//!   reconciler when post-receive never reported), `failed` when git did not.
//! - `events`: an append-only outbox, one row per event, ordered by `seq`. Written in the same
//!   transaction as the change it reports, so an event is never lost and never invented.
//! - `event_consumers`: how far each consumer has read.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum BranchRules {
    Table,
    Id,
    RepoId,
    Pattern,
    BlockForcePush,
    BlockDeletion,
    RequireChangeRequest,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum RefUpdates {
    Table,
    Id,
    PushId,
    RepoId,
    RefName,
    BeforeOid,
    AfterOid,
    Forced,
    PusherId,
    TokenId,
    Status,
    HistoryKept,
    CreatedAt,
    SettledAt,
}

#[derive(DeriveIden)]
enum Events {
    Table,
    Seq,
    Id,
    Kind,
    RepoId,
    Payload,
    CreatedAt,
}

#[derive(DeriveIden)]
enum EventConsumers {
    Table,
    Name,
    LastSeq,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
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

fn id(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .string_len(26)
        .not_null()
        .primary_key()
        .to_owned()
}

fn flag(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .boolean()
        .not_null()
        .default(false)
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(BranchRules::Table)
                    .col(id(BranchRules::Id))
                    .col(
                        ColumnDef::new(BranchRules::RepoId)
                            .string_len(26)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(BranchRules::Pattern)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(flag(BranchRules::BlockForcePush))
                    .col(flag(BranchRules::BlockDeletion))
                    .col(flag(BranchRules::RequireChangeRequest))
                    .col(at(BranchRules::CreatedAt))
                    .col(at(BranchRules::UpdatedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(BranchRules::Table, BranchRules::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("branch_rules_repo_pattern")
                    .table(BranchRules::Table)
                    .col(BranchRules::RepoId)
                    .col(BranchRules::Pattern)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(RefUpdates::Table)
                    .col(id(RefUpdates::Id))
                    .col(ColumnDef::new(RefUpdates::PushId).string_len(26).not_null())
                    .col(ColumnDef::new(RefUpdates::RepoId).string_len(26).not_null())
                    .col(
                        ColumnDef::new(RefUpdates::RefName)
                            .string_len(1024)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(RefUpdates::BeforeOid)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(RefUpdates::AfterOid)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(flag(RefUpdates::Forced))
                    .col(ColumnDef::new(RefUpdates::PusherId).string_len(26).null())
                    .col(ColumnDef::new(RefUpdates::TokenId).string_len(26).null())
                    .col(ColumnDef::new(RefUpdates::Status).string_len(16).not_null())
                    .col(flag(RefUpdates::HistoryKept))
                    .col(at(RefUpdates::CreatedAt))
                    .col(at_opt(RefUpdates::SettledAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(RefUpdates::Table, RefUpdates::RepoId)
                            .to(Repos::Table, Repos::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        for (name, cols) in [
            ("ref_updates_repo", vec![RefUpdates::RepoId, RefUpdates::Id]),
            ("ref_updates_push", vec![RefUpdates::PushId]),
            (
                "ref_updates_status",
                vec![RefUpdates::Status, RefUpdates::CreatedAt],
            ),
        ] {
            let mut idx = Index::create();
            idx.name(name).table(RefUpdates::Table);
            for c in cols {
                idx.col(c);
            }
            manager.create_index(idx.to_owned()).await?;
        }

        manager
            .create_table(
                Table::create()
                    .table(Events::Table)
                    .col(
                        ColumnDef::new(Events::Seq)
                            .big_integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Events::Id)
                            .string_len(26)
                            .not_null()
                            .unique_key(),
                    )
                    .col(ColumnDef::new(Events::Kind).string_len(64).not_null())
                    // No foreign key: an event outlives the repository it was about.
                    .col(ColumnDef::new(Events::RepoId).string_len(26).null())
                    .col(ColumnDef::new(Events::Payload).text().not_null())
                    .col(at(Events::CreatedAt))
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(EventConsumers::Table)
                    .col(
                        ColumnDef::new(EventConsumers::Name)
                            .string_len(128)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(EventConsumers::LastSeq)
                            .big_integer()
                            .not_null(),
                    )
                    .col(at(EventConsumers::UpdatedAt))
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for t in [
            EventConsumers::Table.into_iden(),
            Events::Table.into_iden(),
            RefUpdates::Table.into_iden(),
            BranchRules::Table.into_iden(),
        ] {
            manager
                .drop_table(Table::drop().table(t).to_owned())
                .await?;
        }
        Ok(())
    }
}
