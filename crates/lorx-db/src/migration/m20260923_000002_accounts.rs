//! Accounts (Step 1a): users, their emails and passwords, pending sign-ups, password resets,
//! sessions, the audit log and the cloud waitlist.
//!
//! An account exists only once someone has proven its email address. Until then a sign-up is a
//! `pending_signups` row bound to the browser that made it (by a nonce), so nobody can hold a
//! username or an address they have not proven, and several people can have a pending sign-up
//! for one address without affecting each other: the first to verify gets the account.
//!
//! Uniqueness that matters for security is enforced by the database, not by code that checks
//! first: `username_key` and `address_key` hold the lowercase form, so `Anna` and `anna` cannot
//! both exist, and a reset token hash can only be claimed once by the conditional update in
//! the store.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
    Username,
    UsernameKey,
    Name,
    Kind,
    PendingTeamName,
    Plan,
    SecurityStamp,
    CreatedAt,
    VerifiedAt,
    DisabledAt,
}

#[derive(DeriveIden)]
enum Emails {
    Table,
    Id,
    UserId,
    Address,
    AddressKey,
    IsPrimary,
    VerifiedAt,
    CreatedAt,
}

#[derive(DeriveIden)]
enum PasswordCredentials {
    Table,
    UserId,
    Hash,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum PendingSignups {
    Table,
    Id,
    Email,
    EmailKey,
    Username,
    UsernameKey,
    Name,
    Kind,
    TeamName,
    Plan,
    PasswordHash,
    ExistingUserId,
    NonceHash,
    CodeHash,
    Attempts,
    Sends,
    CreatedAt,
    LastSentAt,
    CodeExpiresAt,
    ExpiresAt,
    ConsumedAt,
}

#[derive(DeriveIden)]
enum PasswordResets {
    Table,
    Id,
    UserId,
    TokenHash,
    RequestedIp,
    CreatedAt,
    ExpiresAt,
    UsedAt,
}

#[derive(DeriveIden)]
enum Sessions {
    Table,
    Id,
    UserId,
    TokenHash,
    Method,
    Name,
    Ip,
    UserAgent,
    Remember,
    CreatedAt,
    LastUsedAt,
    ExpiresAt,
    RevokedAt,
}

#[derive(DeriveIden)]
enum AuditEvents {
    Table,
    Id,
    OccurredAt,
    ActorKind,
    ActorId,
    Action,
    SubjectUserId,
    OrgId,
    Ip,
    UserAgent,
    RequestId,
    Details,
}

#[derive(DeriveIden)]
enum WaitlistEntries {
    Table,
    Id,
    EmailKey,
    Plan,
    CreatedAt,
}

fn id(col: impl IntoIden) -> ColumnDef {
    ColumnDef::new(col)
        .string_len(26)
        .not_null()
        .primary_key()
        .to_owned()
}

fn fk_user(col: impl IntoIden) -> ColumnDef {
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

fn cascade(from_table: impl IntoIden, from_col: impl IntoIden) -> ForeignKeyCreateStatement {
    ForeignKey::create()
        .from(from_table, from_col)
        .to(Users::Table, Users::Id)
        .on_delete(ForeignKeyAction::Cascade)
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.create_table(
            Table::create()
                .table(Users::Table)
                .col(id(Users::Id))
                .col(ColumnDef::new(Users::Username).string_len(39).not_null())
                .col(
                    ColumnDef::new(Users::UsernameKey)
                        .string_len(39)
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(Users::Name).string_len(100).not_null())
                .col(ColumnDef::new(Users::Kind).string_len(16).not_null())
                .col(
                    ColumnDef::new(Users::PendingTeamName)
                        .string_len(100)
                        .null(),
                )
                .col(ColumnDef::new(Users::Plan).string_len(16).not_null())
                // Rotated when the password changes: device cookies signed with the old stamp
                // stop counting as known devices.
                .col(
                    ColumnDef::new(Users::SecurityStamp)
                        .string_len(32)
                        .not_null(),
                )
                .col(at(Users::CreatedAt))
                .col(at_opt(Users::VerifiedAt))
                .col(at_opt(Users::DisabledAt))
                .to_owned(),
        )
        .await?;

        m.create_table(
            Table::create()
                .table(Emails::Table)
                .col(id(Emails::Id))
                .col(fk_user(Emails::UserId))
                .col(ColumnDef::new(Emails::Address).string_len(254).not_null())
                .col(
                    ColumnDef::new(Emails::AddressKey)
                        .string_len(254)
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(Emails::IsPrimary).boolean().not_null())
                .col(at_opt(Emails::VerifiedAt))
                .col(at(Emails::CreatedAt))
                .foreign_key(&mut cascade(Emails::Table, Emails::UserId))
                .to_owned(),
        )
        .await?;
        m.create_index(
            Index::create()
                .name("emails_user")
                .table(Emails::Table)
                .col(Emails::UserId)
                .to_owned(),
        )
        .await?;

        m.create_table(
            Table::create()
                .table(PasswordCredentials::Table)
                .col(
                    ColumnDef::new(PasswordCredentials::UserId)
                        .string_len(26)
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(PasswordCredentials::Hash).text().not_null())
                .col(at(PasswordCredentials::UpdatedAt))
                .foreign_key(&mut cascade(
                    PasswordCredentials::Table,
                    PasswordCredentials::UserId,
                ))
                .to_owned(),
        )
        .await?;

        let s64 = |c: PendingSignups| ColumnDef::new(c).string_len(64).not_null().to_owned();
        m.create_table(
            Table::create()
                .table(PendingSignups::Table)
                .col(id(PendingSignups::Id))
                .col(
                    ColumnDef::new(PendingSignups::Email)
                        .string_len(254)
                        .not_null(),
                )
                // Not unique: several pending sign-ups may name one address; the first to prove
                // it gets the account.
                .col(
                    ColumnDef::new(PendingSignups::EmailKey)
                        .string_len(254)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::Username)
                        .string_len(39)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::UsernameKey)
                        .string_len(39)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::Name)
                        .string_len(100)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::Kind)
                        .string_len(16)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::TeamName)
                        .string_len(100)
                        .null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::Plan)
                        .string_len(16)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::PasswordHash)
                        .text()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(PendingSignups::ExistingUserId)
                        .string_len(26)
                        .null(),
                )
                .col(s64(PendingSignups::NonceHash).unique_key().to_owned())
                .col(s64(PendingSignups::CodeHash))
                .col(
                    ColumnDef::new(PendingSignups::Attempts)
                        .integer()
                        .not_null()
                        .default(0),
                )
                .col(
                    ColumnDef::new(PendingSignups::Sends)
                        .integer()
                        .not_null()
                        .default(1),
                )
                .col(at(PendingSignups::CreatedAt))
                .col(at(PendingSignups::LastSentAt))
                .col(at(PendingSignups::CodeExpiresAt))
                .col(at(PendingSignups::ExpiresAt))
                .col(at_opt(PendingSignups::ConsumedAt))
                .to_owned(),
        )
        .await?;
        m.create_index(
            Index::create()
                .name("pending_signups_expires")
                .table(PendingSignups::Table)
                .col(PendingSignups::ExpiresAt)
                .to_owned(),
        )
        .await?;

        m.create_table(
            Table::create()
                .table(PasswordResets::Table)
                .col(id(PasswordResets::Id))
                .col(fk_user(PasswordResets::UserId))
                .col(
                    ColumnDef::new(PasswordResets::TokenHash)
                        .string_len(64)
                        .not_null()
                        .unique_key(),
                )
                .col(
                    ColumnDef::new(PasswordResets::RequestedIp)
                        .string_len(64)
                        .null(),
                )
                .col(at(PasswordResets::CreatedAt))
                .col(at(PasswordResets::ExpiresAt))
                .col(at_opt(PasswordResets::UsedAt))
                .foreign_key(&mut cascade(PasswordResets::Table, PasswordResets::UserId))
                .to_owned(),
        )
        .await?;

        m.create_table(
            Table::create()
                .table(Sessions::Table)
                .col(id(Sessions::Id))
                .col(fk_user(Sessions::UserId))
                .col(
                    ColumnDef::new(Sessions::TokenHash)
                        .string_len(64)
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(Sessions::Method).string_len(16).not_null())
                .col(ColumnDef::new(Sessions::Name).string_len(200).not_null())
                .col(ColumnDef::new(Sessions::Ip).string_len(64).null())
                .col(ColumnDef::new(Sessions::UserAgent).string_len(400).null())
                .col(ColumnDef::new(Sessions::Remember).boolean().not_null())
                .col(at(Sessions::CreatedAt))
                .col(at(Sessions::LastUsedAt))
                .col(at(Sessions::ExpiresAt))
                .col(at_opt(Sessions::RevokedAt))
                .foreign_key(&mut cascade(Sessions::Table, Sessions::UserId))
                .to_owned(),
        )
        .await?;
        m.create_index(
            Index::create()
                .name("sessions_user")
                .table(Sessions::Table)
                .col(Sessions::UserId)
                .to_owned(),
        )
        .await?;

        // No foreign key to users: the audit log outlives the accounts it mentions.
        m.create_table(
            Table::create()
                .table(AuditEvents::Table)
                .col(id(AuditEvents::Id))
                .col(at(AuditEvents::OccurredAt))
                .col(
                    ColumnDef::new(AuditEvents::ActorKind)
                        .string_len(16)
                        .not_null(),
                )
                .col(ColumnDef::new(AuditEvents::ActorId).string_len(26).null())
                .col(
                    ColumnDef::new(AuditEvents::Action)
                        .string_len(64)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(AuditEvents::SubjectUserId)
                        .string_len(26)
                        .null(),
                )
                .col(ColumnDef::new(AuditEvents::OrgId).string_len(26).null())
                .col(ColumnDef::new(AuditEvents::Ip).string_len(64).null())
                .col(
                    ColumnDef::new(AuditEvents::UserAgent)
                        .string_len(400)
                        .null(),
                )
                .col(
                    ColumnDef::new(AuditEvents::RequestId)
                        .string_len(32)
                        .not_null(),
                )
                .col(ColumnDef::new(AuditEvents::Details).text().not_null())
                .to_owned(),
        )
        .await?;
        m.create_index(
            Index::create()
                .name("audit_subject")
                .table(AuditEvents::Table)
                .col(AuditEvents::SubjectUserId)
                .col(AuditEvents::OccurredAt)
                .to_owned(),
        )
        .await?;
        m.create_index(
            Index::create()
                .name("audit_occurred")
                .table(AuditEvents::Table)
                .col(AuditEvents::OccurredAt)
                .to_owned(),
        )
        .await?;

        m.create_table(
            Table::create()
                .table(WaitlistEntries::Table)
                .col(id(WaitlistEntries::Id))
                .col(
                    ColumnDef::new(WaitlistEntries::EmailKey)
                        .string_len(254)
                        .not_null()
                        .unique_key(),
                )
                .col(
                    ColumnDef::new(WaitlistEntries::Plan)
                        .string_len(16)
                        .not_null(),
                )
                .col(at(WaitlistEntries::CreatedAt))
                .to_owned(),
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for t in [
            WaitlistEntries::Table.into_iden(),
            AuditEvents::Table.into_iden(),
            Sessions::Table.into_iden(),
            PasswordResets::Table.into_iden(),
            PendingSignups::Table.into_iden(),
            PasswordCredentials::Table.into_iden(),
            Emails::Table.into_iden(),
            Users::Table.into_iden(),
        ] {
            m.drop_table(Table::drop().table(t).to_owned()).await?;
        }
        Ok(())
    }
}
