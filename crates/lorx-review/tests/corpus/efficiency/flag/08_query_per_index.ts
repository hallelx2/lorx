export async function load(db: Db, ids: string[]) {
  const rows = [];
  for (let i = 0; i < ids.length; i++) {
    rows.push(await db.query("SELECT * FROM runs WHERE id = $1", [ids[i]]));
  }
  return rows;
}
