pub async fn rows(db: &Db, ids: &[i64]) {
    for i in 0..ids.len() {
        let _row = db.fetch_one("SELECT * FROM runs WHERE id = $1", ids[i]).await;
    }
}
