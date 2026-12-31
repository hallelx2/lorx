"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useState } from "react";
import { Brand } from "./Brand";

export function PublicNav({ docsHref = "/docs" }: { docsHref?: string }) {
  const pathname = usePathname();
  const [open, setOpen] = useState(false);
  const links = [
    ["/product", "Product"],
    ["/benchmarks", "Benchmarks"],
    ["/bit", "bit"],
    [docsHref, "Docs"],
    ["/pricing", "Pricing"],
  ] as const;
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div className="rail rail-l" aria-hidden="true" />
      <div className="rail rail-r" aria-hidden="true" />
      <span className="plus frame-plus tl" aria-hidden="true" />
      <span className="plus frame-plus tr" aria-hidden="true" />
      <span className="plus frame-plus bl" aria-hidden="true" />
      <span className="plus frame-plus br" aria-hidden="true" />
      <header className="nav">
        <Brand />
        <nav className="nav-links" aria-label="Primary">
          {links.map(([href, label]) => (
            <Link key={href} href={href} aria-current={pathname === href || pathname.startsWith(`${href}/`) ? "page" : undefined}>
              {label}
            </Link>
          ))}
        </nav>
        <div className="nav-actions">
          <Link className="text-link sign-desktop" href="/sign-in">
            Sign in
          </Link>
          <Link className="nav-cta" href="/sign-up">
            Get started
          </Link>
          <button type="button" className="menu-btn" aria-expanded={open} aria-controls="nav-menu" onClick={() => setOpen((v) => !v)}>
            Menu
          </button>
        </div>
      </header>
      <div id="nav-menu" className="nav-menu" hidden={!open}>
        {links.map(([href, label]) => (
          <Link key={href} href={href} onClick={() => setOpen(false)}>
            {label}
          </Link>
        ))}
        <Link href="/sign-in" onClick={() => setOpen(false)}>
          Sign in
        </Link>
      </div>
    </>
  );
}
