//! Lorx is hosted, with a Free plan and a Pro plan (HAL-1642): no self-hosted edition, no Cloud
//! waitlist. Accounts made as `self` or `cloud` are on Free; a pending sign-up or a waitlist entry
//! that asked for Cloud now asks for Pro.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden, Clone, Copy)]
enum Users {
    Table,
    Plan,
}

#[derive(DeriveIden, Clone, Copy)]
enum PendingSignups {
    Table,
    Plan,
}

#[derive(DeriveIden, Clone, Copy)]
enum WaitlistEntries {
    Table,
    Plan,
}

async fn rename(
    manager: &SchemaManager<'_>,
    table: impl IntoIden + Clone,
    col: impl IntoIden + Clone,
    from: &str,
    to: &str,
) -> Result<(), DbErr> {
    manager
        .exec_stmt(
            Query::update()
                .table(table)
                .value(col.clone(), to)
                .and_where(Expr::col(col).eq(from))
                .to_owned(),
        )
        .await
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Everyone is on Free until Pro opens, whatever they chose.
        rename(manager, Users::Table, Users::Plan, "self", "free").await?;
        rename(manager, Users::Table, Users::Plan, "cloud", "free").await?;
        rename(
            manager,
            PendingSignups::Table,
            PendingSignups::Plan,
            "self",
            "free",
        )
        .await?;
        rename(
            manager,
            PendingSignups::Table,
            PendingSignups::Plan,
            "cloud",
            "pro",
        )
        .await?;
        rename(
            manager,
            WaitlistEntries::Table,
            WaitlistEntries::Plan,
            "cloud",
            "pro",
        )
        .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        rename(manager, Users::Table, Users::Plan, "free", "self").await?;
        rename(
            manager,
            PendingSignups::Table,
            PendingSignups::Plan,
            "free",
            "self",
        )
        .await?;
        rename(
            manager,
            PendingSignups::Table,
            PendingSignups::Plan,
            "pro",
            "cloud",
        )
        .await?;
        rename(
            manager,
            WaitlistEntries::Table,
            WaitlistEntries::Plan,
            "pro",
            "cloud",
        )
        .await
    }
}
