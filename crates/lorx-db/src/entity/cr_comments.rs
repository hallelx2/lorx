use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "cr_comments")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub cr_id: String,
    pub thread_id: Option<String>,
    pub author_id: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    pub review_id: Option<String>,
    pub revision: Option<i32>,
    pub path: Option<String>,
    pub side: Option<String>,
    pub line: Option<i32>,
    pub end_line: Option<i32>,
    pub resolved_at: Option<DateTimeUtc>,
    pub resolved_by_id: Option<String>,
    pub edited_at: Option<DateTimeUtc>,
    pub deleted_at: Option<DateTimeUtc>,
    pub created_at: DateTimeUtc,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_from: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_author: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
