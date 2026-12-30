import Link from "next/link";
import { Brand } from "@/module/public/components/Brand";

export function DocsTop() {
  return (
    <header className="docs-top">
      <div className="docs-bar">
        <Brand />
        <Link className="docs-label" href="/docs">
          Docs
        </Link>
        <button type="button" className="docs-search" data-search-open aria-label="Search docs">
          <span>Search docs</span>
          <kbd>Ctrl K</kbd>
        </button>
        <nav aria-label="Site">
          <Link href="/product">Product</Link>
          <Link href="/benchmarks">Benchmarks</Link>
          <Link href="/changelog">Changelog</Link>
          <Link className="nav-cta" href="/sign-up">
            Get started
          </Link>
        </nav>
      </div>
    </header>
  );
}
