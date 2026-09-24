// The link in a password reset email. The sign-in page holds the reset step, so this only
// carries the token there; the token never reaches a server log beyond this redirect.
import { redirect } from "next/navigation";

export default async function Page({ searchParams }: { searchParams: Promise<{ token?: string | string[] }> }) {
  const { token } = await searchParams;
  const t = Array.isArray(token) ? token[0] : token;
  redirect(t ? `/register?reset=${encodeURIComponent(t)}#signin` : "/register#signin");
}
