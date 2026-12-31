import Link from "next/link";
import { Brand } from "@/module/public/components/Brand";

export function DocsTop({
  homeHref,
  brandHref,
  productHref,
  benchmarksHref,
  changelogHref,
  signUpHref,
}: {
  homeHref: string;
  brandHref: string;
  productHref: string;
  benchmarksHref: string;
  changelogHref: string;
  signUpHref: string;
}) {
  return (
    <header className="docs-top">
      <div className="docs-bar">
        <Brand href={brandHref} />
        <Link className="docs-label" href={homeHref}>
          Docs
        </Link>
        <button type="button" className="docs-search" data-search-open aria-label="Search docs">
          <span>Search docs</span>
          <kbd>Ctrl K</kbd>
        </button>
        <nav aria-label="Site">
          <Link href={productHref}>Product</Link>
          <Link href={benchmarksHref}>Benchmarks</Link>
          <Link href={changelogHref}>Changelog</Link>
          <Link className="nav-cta" href={signUpHref}>
            Get started
          </Link>
        </nav>
      </div>
    </header>
  );
}
