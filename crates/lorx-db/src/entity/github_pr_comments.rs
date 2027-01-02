use sea_orm::entity::prelude::*;

/// The GitHub comment Lorx keeps for one pull request.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "github_pr_comments")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub github_owner: String,
    pub github_name: String,
    pub github_owner_key: String,
    pub github_name_key: String,
    pub pull_number: i64,
    pub installation_id: i64,
    /// GitHub's comment id, once the comment has been posted.
    pub comment_id: Option<i64>,
    pub head_sha: String,
    /// Last body successfully written to GitHub, so an unchanged comment is not patched again.
    pub body: Option<String>,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
