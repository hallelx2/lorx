use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "runs")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub workflow: String,
    pub trigger: String,
    pub trigger_detail: String,
    pub actor_id: Option<String>,
    pub commit_sha: String,
    pub branch: Option<String>,
    pub status: String,
    pub attempt: i32,
    pub problems: String,
    pub created_at: DateTimeUtc,
    pub started_at: Option<DateTimeUtc>,
    pub finished_at: Option<DateTimeUtc>,
    /// `fail_fast: false` (HAL-2145).
    pub keep_going: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
