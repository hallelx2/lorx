export async function run(db: Db, id: string) {
  return db.query(`SELECT * FROM runs WHERE id = ${id}`);
}
