export function profile(req: Req, res: Res) {
  const { email, password } = req.user;
  res.json({ email, password });
}
