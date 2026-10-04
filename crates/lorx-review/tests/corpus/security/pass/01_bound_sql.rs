pub async fn by_email(pool: &Pool, email: &str) {
    sqlx::query("SELECT * FROM users WHERE email = $1").bind(email).fetch_one(pool).await.unwrap();
}
