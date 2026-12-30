import { PublicNav } from "@/module/public/components/PublicNav";
import { docsUrl } from "@/module/public/hosts.server";

export default async function AuthLayout({ children }: { children: React.ReactNode }) {
  return (
    <>
      <PublicNav docsHref={await docsUrl()} />
      {children}
    </>
  );
}
