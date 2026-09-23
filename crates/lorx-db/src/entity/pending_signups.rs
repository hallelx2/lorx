use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "pending_signups")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub email: String,
    pub email_key: String,
    pub username: String,
    pub username_key: String,
    pub name: String,
    pub kind: String,
    pub team_name: Option<String>,
    pub plan: String,
    #[sea_orm(column_type = "Text")]
    pub password_hash: String,
    /// Set when the address already had an account at sign-up: the row exists so this sign-up
    /// behaves exactly like any other, but it can never complete.
    pub existing_user_id: Option<String>,
    pub nonce_hash: String,
    pub code_hash: String,
    pub attempts: i32,
    pub sends: i32,
    pub created_at: DateTimeUtc,
    pub last_sent_at: DateTimeUtc,
    /// When the current code stops working.
    pub code_expires_at: DateTimeUtc,
    /// When the whole sign-up lapses (resends cannot extend past this).
    pub expires_at: DateTimeUtc,
    pub consumed_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
