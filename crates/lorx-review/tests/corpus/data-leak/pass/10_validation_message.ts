export function weak(res: Res) {
  res.statusCode = 422;
  return res.end(JSON.stringify({ fields: { password: "Use at least 8 characters" } }));
}
