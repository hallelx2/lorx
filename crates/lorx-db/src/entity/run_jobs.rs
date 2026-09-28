use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "run_jobs")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub run_id: String,
    pub key: String,
    pub job: String,
    pub level: i32,
    pub position: i32,
    pub needs: String,
    pub spec: String,
    pub labels: String,
    pub status: String,
    pub runner_id: Option<String>,
    pub lease_until: Option<DateTimeUtc>,
    pub attempt: i32,
    pub result: String,
    pub created_at: DateTimeUtc,
    pub queued_at: Option<DateTimeUtc>,
    pub started_at: Option<DateTimeUtc>,
    pub finished_at: Option<DateTimeUtc>,
    /// SHA-256 of the job token while the job runs (HAL-1612).
    pub job_token_hash: Option<String>,
    pub log_lines: i64,
    pub log_bytes: i64,
    pub log_truncated: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
