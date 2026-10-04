pub async fn rows(pool: &Pool, ids: &[i64]) {
    for id in ids {
        let _row = sqlx::query("SELECT * FROM runs WHERE id = $1").bind(id).fetch_one(pool).await;
    }
}
