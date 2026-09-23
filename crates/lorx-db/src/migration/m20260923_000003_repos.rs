//! Repositories (Step 2, HAL-1433) and step-up confirmations (Step 1a).
//!
//! A repository's name is unique per owner case-insensitively (`name_key`), enforced by the
//! database, and stays reserved while the repository is soft-deleted so a restore never
//! collides. Its git data lives on disk under `repos/<id>.git`.
//!
//! A step-up is a short-lived proof that the person at a session just re-authenticated
//! (the password until passkeys land), required for risky actions.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Repos {
    Table,
    Id,
    OwnerId,
    Name,
    NameKey,
    Description,
    Visibility,
    DefaultBranch,
    CreatedAt,
    UpdatedAt,
    DeletedAt,
    PurgeAfter,
}

#[derive(DeriveIden)]
enum StepUps {
    Table,
    Id,
    SessionId,
    CreatedAt,
    ExpiresAt,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Sessions {
    Table,
    Id,
}

fn id(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .string_len(26)
        .not_null()
        .primary_key()
        .to_owned()
}

fn fk(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col).string_len(26).not_null().to_owned()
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
                    .table(Repos::Table)
                    .col(id(Repos::Id))
                    .col(fk(Repos::OwnerId))
                    .col(ColumnDef::new(Repos::Name).string_len(100).not_null())
                    .col(ColumnDef::new(Repos::NameKey).string_len(100).not_null())
                    .col(
                        ColumnDef::new(Repos::Description)
                            .string_len(350)
                            .not_null()
                            .default(""),
                    )
                    .col(ColumnDef::new(Repos::Visibility).string_len(16).not_null())
                    .col(
                        ColumnDef::new(Repos::DefaultBranch)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(at(Repos::CreatedAt))
                    .col(at(Repos::UpdatedAt))
                    .col(at_opt(Repos::DeletedAt))
                    .col(at_opt(Repos::PurgeAfter))
                    .foreign_key(
                        ForeignKey::create()
                            .from(Repos::Table, Repos::OwnerId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Restrict),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("repos_owner_name")
                    .table(Repos::Table)
                    .col(Repos::OwnerId)
                    .col(Repos::NameKey)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("repos_purge_after")
                    .table(Repos::Table)
                    .col(Repos::PurgeAfter)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(StepUps::Table)
                    .col(id(StepUps::Id))
                    .col(fk(StepUps::SessionId))
                    .col(at(StepUps::CreatedAt))
                    .col(at(StepUps::ExpiresAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(StepUps::Table, StepUps::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(StepUps::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Repos::Table).to_owned())
            .await
    }
}
