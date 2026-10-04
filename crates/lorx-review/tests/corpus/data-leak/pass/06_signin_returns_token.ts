export function signIn(req: Req, res: Res, token: string) {
  res.json({ accessToken: token });
}
