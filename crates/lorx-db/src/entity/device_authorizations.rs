use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "device_authorizations")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub device_code_hash: String,
    pub user_code: String,
    pub client_id: String,
    pub scopes: String,
    pub client_name: String,
    pub client_version: String,
    pub client_host: String,
    pub client_os: String,
    pub client_arch: String,
    pub ip: Option<String>,
    pub created_at: DateTimeUtc,
    pub expires_at: DateTimeUtc,
    pub interval_secs: i32,
    pub last_polled_at: Option<DateTimeUtc>,
    pub status: String,
    pub user_id: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub ssh_key: Option<String>,
    pub ssh_key_fingerprint: Option<String>,
    pub ssh_key_added: bool,
    pub decided_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
