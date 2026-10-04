pub fn save(db: &Db, x: &str) {
    db.run(&format!("replace into t values ('{}')", x));
}
