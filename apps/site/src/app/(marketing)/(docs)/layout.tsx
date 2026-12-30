import { DocsSearchDialog } from "@/module/docs/components/DocsSearchDialog";
import { DocsTop } from "@/module/docs/components/DocsTop";
import { searchIndex } from "@/module/docs/content.server";
import { docsBase, marketingUrl } from "@/module/public/hosts.server";
import { docsHomePath } from "@/module/docs/nav";

export default async function DocsLayout({ children }: { children: React.ReactNode }) {
  const base = await docsBase();
  return (
    <>
      <script dangerouslySetInnerHTML={{ __html: `try{if(localStorage.getItem('lorx-docs-sidebar')==='1')document.documentElement.classList.add('sb-c')}catch(e){}` }} />
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div className="rail rail-l" aria-hidden="true" />
      <div className="rail rail-r" aria-hidden="true" />
      <DocsTop
        homeHref={docsHomePath(base)}
        brandHref={await marketingUrl("/")}
        productHref={await marketingUrl("/product")}
        benchmarksHref={await marketingUrl("/benchmarks")}
        changelogHref={await marketingUrl("/changelog")}
        signUpHref={await marketingUrl("/sign-up")}
      />
      {children}
      <DocsSearchDialog index={searchIndex(base)} />
    </>
  );
}
