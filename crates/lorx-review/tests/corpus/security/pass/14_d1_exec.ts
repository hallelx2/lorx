// A database's exec (D1, SQLite) runs SQL, not a shell.
export async function inspect(env: Env, name: string) {
  await env.DB.exec(`PRAGMA table_info(${name})`);
}
