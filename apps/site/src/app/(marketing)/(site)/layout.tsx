import { PublicFooter } from "@/module/public/components/PublicFooter";
import { PublicNav } from "@/module/public/components/PublicNav";
import { docsUrl } from "@/module/public/hosts.server";

export default async function SiteLayout({ children }: { children: React.ReactNode }) {
  return (
    <>
      <PublicNav docsHref={await docsUrl()} />
      {children}
      <PublicFooter />
    </>
  );
}
