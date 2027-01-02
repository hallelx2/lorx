use sea_orm::entity::prelude::*;

/// A GitHub deployment of a commit on a linked repository, with its latest status.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "github_deployments")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub repo_id: String,
    pub head_sha: String,
    pub deployment_id: i64,
    pub environment: String,
    pub provider: String,
    pub status: String,
    pub environment_url: Option<String>,
    pub log_url: Option<String>,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
