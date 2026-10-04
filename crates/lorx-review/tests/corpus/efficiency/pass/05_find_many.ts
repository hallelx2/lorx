export async function users(ids: string[]) {
  const users = await prisma.user.findMany({ where: { id: { in: ids } } });
  let total = 0;
  for (const u of users) total += u.n;
  return total;
}
