//! The device flow (HAL-1480, RFC 8628) and SSH keys.
//!
//! - `device_authorizations`: a pending sign-in of a device (bit, the phone app), found by the
//!   hash of its device code (the device polls with it) and by its short user code (the person
//!   types it into the browser).
//! - `refresh_tokens`: rotated on every use; each belongs to a family, and a reused one revokes
//!   the family and its session.
//! - `ssh_keys`: public keys on an account. Signing keys arrive through device approval now;
//!   the key management API and authentication keys are HAL-1485.
//! - `tokens.session_id`: an access token belongs to a device session and dies with it.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum DeviceAuthorizations {
    Table,
    Id,
    DeviceCodeHash,
    UserCode,
    ClientId,
    Scopes,
    ClientName,
    ClientVersion,
    ClientHost,
    ClientOs,
    ClientArch,
    Ip,
    CreatedAt,
    ExpiresAt,
    IntervalSecs,
    LastPolledAt,
    Status,
    UserId,
    SshKey,
    SshKeyFingerprint,
    SshKeyAdded,
    DecidedAt,
}

#[derive(DeriveIden)]
enum RefreshTokens {
    Table,
    Id,
    FamilyId,
    SessionId,
    UserId,
    TokenHash,
    CreatedAt,
    ExpiresAt,
    UsedAt,
    RevokedAt,
}

#[derive(DeriveIden)]
enum SshKeys {
    Table,
    Id,
    UserId,
    Kind,
    Title,
    PublicKey,
    Fingerprint,
    CreatedAt,
    LastUsedAt,
}

#[derive(DeriveIden)]
enum Tokens {
    Table,
    SessionId,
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

fn ulid(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col).string_len(26).not_null().to_owned()
}

fn text(col: impl IntoIden, len: u32) -> ColumnDef {
    ColumnDef::new(col)
        .string_len(len)
        .not_null()
        .default("")
        .to_owned()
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
                    .table(DeviceAuthorizations::Table)
                    .col(id(DeviceAuthorizations::Id))
                    .col(
                        ColumnDef::new(DeviceAuthorizations::DeviceCodeHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(DeviceAuthorizations::UserCode)
                            .string_len(8)
                            .not_null()
                            .unique_key(),
                    )
                    .col(text(DeviceAuthorizations::ClientId, 64))
                    .col(text(DeviceAuthorizations::Scopes, 200))
                    .col(text(DeviceAuthorizations::ClientName, 64))
                    .col(text(DeviceAuthorizations::ClientVersion, 64))
                    .col(text(DeviceAuthorizations::ClientHost, 128))
                    .col(text(DeviceAuthorizations::ClientOs, 64))
                    .col(text(DeviceAuthorizations::ClientArch, 32))
                    .col(
                        ColumnDef::new(DeviceAuthorizations::Ip)
                            .string_len(64)
                            .null(),
                    )
                    .col(at(DeviceAuthorizations::CreatedAt))
                    .col(at(DeviceAuthorizations::ExpiresAt))
                    .col(
                        ColumnDef::new(DeviceAuthorizations::IntervalSecs)
                            .integer()
                            .not_null(),
                    )
                    .col(at_opt(DeviceAuthorizations::LastPolledAt))
                    .col(
                        ColumnDef::new(DeviceAuthorizations::Status)
                            .string_len(16)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(DeviceAuthorizations::UserId)
                            .string_len(26)
                            .null(),
                    )
                    .col(ColumnDef::new(DeviceAuthorizations::SshKey).text().null())
                    .col(
                        ColumnDef::new(DeviceAuthorizations::SshKeyFingerprint)
                            .string_len(80)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(DeviceAuthorizations::SshKeyAdded)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(at_opt(DeviceAuthorizations::DecidedAt))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("device_authorizations_expires")
                    .table(DeviceAuthorizations::Table)
                    .col(DeviceAuthorizations::ExpiresAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(RefreshTokens::Table)
                    .col(id(RefreshTokens::Id))
                    .col(ulid(RefreshTokens::FamilyId))
                    .col(ulid(RefreshTokens::SessionId))
                    .col(ulid(RefreshTokens::UserId))
                    .col(
                        ColumnDef::new(RefreshTokens::TokenHash)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(at(RefreshTokens::CreatedAt))
                    .col(at(RefreshTokens::ExpiresAt))
                    .col(at_opt(RefreshTokens::UsedAt))
                    .col(at_opt(RefreshTokens::RevokedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(RefreshTokens::Table, RefreshTokens::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("refresh_tokens_family")
                    .table(RefreshTokens::Table)
                    .col(RefreshTokens::FamilyId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("refresh_tokens_session")
                    .table(RefreshTokens::Table)
                    .col(RefreshTokens::SessionId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("refresh_tokens_expires")
                    .table(RefreshTokens::Table)
                    .col(RefreshTokens::ExpiresAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(SshKeys::Table)
                    .col(id(SshKeys::Id))
                    .col(ulid(SshKeys::UserId))
                    .col(ColumnDef::new(SshKeys::Kind).string_len(16).not_null())
                    .col(text(SshKeys::Title, 128))
                    .col(ColumnDef::new(SshKeys::PublicKey).text().not_null())
                    .col(
                        ColumnDef::new(SshKeys::Fingerprint)
                            .string_len(80)
                            .not_null(),
                    )
                    .col(at(SshKeys::CreatedAt))
                    .col(at_opt(SshKeys::LastUsedAt))
                    .foreign_key(
                        ForeignKey::create()
                            .from(SshKeys::Table, SshKeys::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ssh_keys_user_fingerprint_kind")
                    .table(SshKeys::Table)
                    .col(SshKeys::UserId)
                    .col(SshKeys::Fingerprint)
                    .col(SshKeys::Kind)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Tokens::Table)
                    .add_column(ColumnDef::new(Tokens::SessionId).string_len(26).null())
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("tokens_session")
                    .table(Tokens::Table)
                    .col(Tokens::SessionId)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("tokens_session")
                    .table(Tokens::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Tokens::Table)
                    .drop_column(Tokens::SessionId)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(SshKeys::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(RefreshTokens::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(DeviceAuthorizations::Table).to_owned())
            .await
    }
}
