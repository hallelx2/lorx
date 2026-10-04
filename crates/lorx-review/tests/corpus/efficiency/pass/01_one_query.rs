pub async fn total(pool: &Pool) -> i64 {
    let rows = sqlx::query("SELECT n FROM runs").fetch_all(pool).await.unwrap();
    let mut total = 0;
    for r in rows {
        total += r.n;
    }
    total
}
