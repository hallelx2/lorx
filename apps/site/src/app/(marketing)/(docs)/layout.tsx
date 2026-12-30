import { DocsSearchDialog } from "@/module/docs/components/DocsSearchDialog";
import { DocsTop } from "@/module/docs/components/DocsTop";
import { searchIndex } from "@/module/docs/content.server";
import { PublicFooter } from "@/module/public/components/PublicFooter";

export default function DocsLayout({ children }: { children: React.ReactNode }) {
  return (
    <>
      <script dangerouslySetInnerHTML={{ __html: `try{if(localStorage.getItem('lorx-docs-sidebar')==='1')document.documentElement.classList.add('sb-c')}catch(e){}` }} />
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div className="rail rail-l" aria-hidden="true" />
      <div className="rail rail-r" aria-hidden="true" />
      <DocsTop />
      {children}
      <PublicFooter />
      <DocsSearchDialog index={searchIndex()} />
    </>
  );
}
