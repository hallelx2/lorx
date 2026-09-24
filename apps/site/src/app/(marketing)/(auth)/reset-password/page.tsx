// The link in a password reset email: /reset-password#token=<token>. The token sits after `#`,
// which browsers never send to a server, so it reaches no log; the page hands it to the
// sign-in page's reset step in the browser. Links mailed before the token moved into the
// fragment carry ?token=, and are carried across here.
import { redirect } from "next/navigation";
import { ResetRedirect } from "@/module/site/components/ResetRedirect";

export default async function Page({ searchParams }: { searchParams: Promise<{ token?: string | string[] }> }) {
  const { token } = await searchParams;
  const legacy = Array.isArray(token) ? token[0] : token;
  if (legacy) redirect(`/register#reset=${encodeURIComponent(legacy)}`);
  return <ResetRedirect />;
}
