use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "cr_reviews")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub cr_id: String,
    pub author_id: Option<String>,
    pub verdict: String,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    pub revision: i32,
    pub head_sha: String,
    pub created_at: DateTimeUtc,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_from: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub imported_author: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
