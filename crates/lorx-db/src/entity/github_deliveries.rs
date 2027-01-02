use sea_orm::entity::prelude::*;

/// One GitHub App webhook delivery, keyed by `X-GitHub-Delivery`.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "github_deliveries")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub event: String,
    pub payload: String,
    /// `pending`, `processing`, `done`, `failed` or `exhausted`.
    pub status: String,
    pub attempts: i32,
    pub received_at: DateTimeUtc,
    pub processed_at: Option<DateTimeUtc>,
    /// Why the last try failed, with secrets removed. Set while failed or exhausted.
    pub error: Option<String>,
    /// When a failed delivery may be tried again.
    pub next_attempt_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
