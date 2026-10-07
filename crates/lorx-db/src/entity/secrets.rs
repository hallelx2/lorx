use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "secrets")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// `repo` or `account`.
    pub scope: String,
    /// The repository's id, or the account's.
    pub owner_id: String,
    pub name: String,
    /// Base64: the value sealed with its data key.
    #[sea_orm(column_type = "Text")]
    pub ciphertext: String,
    /// Base64: the value's nonce.
    pub nonce: String,
    /// Base64: the data key sealed with the key-encryption key (its nonce first).
    #[sea_orm(column_type = "Text")]
    pub data_key: String,
    /// Which key-encryption key sealed the data key.
    pub kek_id: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
    pub updated_by: Option<String>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
