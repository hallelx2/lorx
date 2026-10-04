pub async fn by_email(db: &Db, email: &str) {
    let sql = format!("SELECT * FROM users WHERE email = '{}'", email);
    db.execute(&sql).await;
}
