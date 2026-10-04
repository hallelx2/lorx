export async function drain(db: Db) {
  let more = true;
  while (more) {
    const page = await db.query("SELECT * FROM jobs LIMIT 100");
    more = page.length > 0;
  }
}
