use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "change_requests")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    pub author_id: Option<String>,
    pub base_ref: String,
    pub head_ref: String,
    pub state: String,
    pub base_sha: String,
    pub head_sha: String,
    pub merge_base_sha: String,
    pub head_deleted: bool,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
    pub closed_at: Option<DateTimeUtc>,
    pub merged_at: Option<DateTimeUtc>,
    pub merged_by_id: Option<String>,
    pub merge_sha: Option<String>,
    pub mergeable: String,
    #[sea_orm(column_type = "Text")]
    pub conflicts: String,
    pub mergeable_head: Option<String>,
    pub mergeable_base: Option<String>,
    pub mergeable_at: Option<DateTimeUtc>,
    pub merged_change_base: Option<String>,
    pub merged_change_tip: Option<String>,
    pub auto_merge_method: Option<String>,
    pub auto_merge_delete_branch: bool,
    #[sea_orm(column_type = "Text", nullable)]
    pub auto_merge_title: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub auto_merge_message: Option<String>,
    pub auto_merge_by_id: Option<String>,
    pub auto_merge_at: Option<DateTimeUtc>,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_from: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_author: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
