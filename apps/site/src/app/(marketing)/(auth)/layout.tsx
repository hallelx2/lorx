import { PublicNav } from "@/module/public/components/PublicNav";

export default function AuthLayout({ children }: { children: React.ReactNode }) {
  return (
    <>
      <PublicNav />
      {children}
    </>
  );
}
