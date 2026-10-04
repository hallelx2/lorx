export async function runs(ids: string[]) {
  return Promise.all(ids.map((id) => fetch(`/api/runs/${id}`)));
}
