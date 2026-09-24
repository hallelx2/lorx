use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "ref_updates")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub push_id: String,
    pub repo_id: String,
    pub ref_name: String,
    pub before_oid: String,
    pub after_oid: String,
    pub forced: bool,
    pub pusher_id: Option<String>,
    pub token_id: Option<String>,
    pub status: String,
    pub history_kept: bool,
    pub created_at: DateTimeUtc,
    pub settled_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
