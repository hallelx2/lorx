export async function run(id: string) {
  return sql`SELECT * FROM runs WHERE id = ${id}`;
}
