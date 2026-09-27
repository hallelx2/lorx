"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";
import { BrandMark } from "./BrandMark";

const LINKS = [
  ["/about", "About"],
  ["/product", "Product"],
  ["/pricing", "Pricing"],
  ["/company", "Company"],
  ["/docs", "Docs"],
] as const;

type Theme = "light" | "dark";
const currentTheme = (): Theme => (document.documentElement.dataset.theme === "dark" ? "dark" : "light");

/** Ported from the nav template in design-source/site/js/lorx.js. */
export function Nav() {
  const pathname = usePathname();
  const [menuOpen, setMenuOpen] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const [theme, setTheme] = useState<Theme>("light");

  useEffect(() => setMenuOpen(false), [pathname]);

  useEffect(() => {
    const root = document.documentElement;
    if (!root.dataset.theme) root.dataset.theme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    setTheme(currentTheme());
    // an explicit choice persists; otherwise follow the OS setting live
    const mq = matchMedia("(prefers-color-scheme: dark)");
    const onOs = (e: MediaQueryListEvent) => {
      let saved: string | null = null;
      try {
        saved = localStorage.getItem("lorx-theme");
      } catch {}
      if (!saved) apply(e.matches ? "dark" : "light", false);
    };
    mq.addEventListener("change", onOs);
    const onScroll = () => setScrolled(scrollY > 10);
    addEventListener("scroll", onScroll, { passive: true });
    onScroll();
    return () => {
      mq.removeEventListener("change", onOs);
      removeEventListener("scroll", onScroll);
    };
  }, []);

  function apply(t: Theme, save: boolean) {
    const root = document.documentElement;
    root.classList.add("theme-switching");
    root.dataset.theme = t;
    setTheme(t);
    if (save)
      try {
        localStorage.setItem("lorx-theme", t);
        localStorage.setItem("lorx-theme-pref", t);
      } catch {}
    setTimeout(() => root.classList.remove("theme-switching"), 350);
  }

  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <header className={`nav${scrolled ? " scrolled" : ""}${menuOpen ? " menu-open" : ""}`} data-od-id="topnav">
        <div className="container nav-row">
          <Link href="/" className="brand" aria-label="Lorx home">
            <BrandMark />
            Lorx
          </Link>
          <nav className="nav-links" id="nav-links" aria-label="Primary">
            {LINKS.map(([href, label]) => (
              <Link key={href} href={href} aria-current={pathname === href ? "page" : undefined}>
                {label}
              </Link>
            ))}
            {/* The bar has no room for these on a phone: they live in the menu there. */}
            <Link href="/register#signin" className="menu-only">
              Sign in
            </Link>
            <button
              type="button"
              className="menu-only menu-theme"
              data-theme-toggle-menu=""
              onClick={() => apply(currentTheme() === "dark" ? "light" : "dark", true)}
            >
              {theme === "dark" ? "Light mode" : "Dark mode"}
            </button>
          </nav>
          <div className="nav-cta">
            <button
              className="theme-btn"
              type="button"
              data-theme-toggle=""
              data-od-id="theme-toggle"
              aria-label={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
              onClick={() => apply(currentTheme() === "dark" ? "light" : "dark", true)}
            >
              <svg className="sun" viewBox="0 0 24 24" aria-hidden="true">
                <g fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round">
                  <circle cx="12" cy="12" r="4" />
                  <path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4" />
                </g>
              </svg>
              <svg className="moon" viewBox="0 0 24 24" aria-hidden="true">
                <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinejoin="round" />
              </svg>
            </button>
            <Link href="/register#signin" className="signin">
              Sign in
            </Link>
            <Link href="/register" className="btn btn-accent btn-sm" data-od-id="nav-register">
              Get started
            </Link>
            <button
              className="menu-btn"
              aria-label={menuOpen ? "Close menu" : "Open menu"}
              aria-expanded={menuOpen}
              aria-controls="nav-links"
              onClick={() => setMenuOpen((o) => !o)}
            >
              <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
                <path d="M4 8h16M4 16h16" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
              </svg>
            </button>
          </div>
        </div>
      </header>
    </>
  );
}
