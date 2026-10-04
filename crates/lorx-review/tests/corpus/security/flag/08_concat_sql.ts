export async function remove(db: Db, id: string) {
  return db.query("DELETE FROM jobs WHERE id = " + id);
}
