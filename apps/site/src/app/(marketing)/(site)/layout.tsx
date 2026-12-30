import { PublicFooter } from "@/module/public/components/PublicFooter";
import { PublicNav } from "@/module/public/components/PublicNav";

export default function SiteLayout({ children }: { children: React.ReactNode }) {
  return (
    <>
      <PublicNav />
      {children}
      <PublicFooter />
    </>
  );
}
