//! A key-value cache for results of reading code that never change for a given commit.

use chrono::{DateTime, Utc};
use sea_orm::{ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, sea_query::Expr};

use crate::{Error, Store, entity::code_cache};

impl Store {
    /// A cached value, if there is one. Marks it used, at most once a day.
    pub async fn code_cache_get(
        &self,
        repo_id: &str,
        kind: &str,
        key: &str,
    ) -> Result<Option<String>, Error> {
        let row =
            code_cache::Entity::find_by_id((repo_id.to_owned(), kind.to_owned(), key.to_owned()))
                .one(&self.db)
                .await?;
        if let Some(r) = &row
            && Utc::now() - r.used_at > chrono::Duration::days(1)
        {
            code_cache::Entity::update_many()
                .col_expr(code_cache::Column::UsedAt, Expr::value(Utc::now()))
                .filter(code_cache::Column::RepoId.eq(repo_id))
                .filter(code_cache::Column::Kind.eq(kind))
                .filter(code_cache::Column::Key.eq(key))
                .exec(&self.db)
                .await?;
        }
        Ok(row.map(|r| r.value))
    }

    /// Stores a value (a second writer of the same key changes nothing: the value is the same).
    pub async fn code_cache_put(
        &self,
        repo_id: &str,
        kind: &str,
        key: &str,
        value: &str,
    ) -> Result<(), Error> {
        let now = Utc::now();
        code_cache::Entity::insert(code_cache::ActiveModel {
            repo_id: Set(repo_id.to_owned()),
            kind: Set(kind.to_owned()),
            key: Set(key.to_owned()),
            value: Set(value.to_owned()),
            created_at: Set(now),
            used_at: Set(now),
        })
        .on_conflict_do_nothing_on([
            code_cache::Column::RepoId,
            code_cache::Column::Kind,
            code_cache::Column::Key,
        ])
        .exec(&self.db)
        .await?;
        Ok(())
    }

    /// Removes entries not read since `before`. Returns how many.
    pub async fn code_cache_sweep(&self, before: DateTime<Utc>) -> Result<u64, Error> {
        Ok(code_cache::Entity::delete_many()
            .filter(code_cache::Column::UsedAt.lt(before))
            .exec(&self.db)
            .await?
            .rows_affected)
    }
}
