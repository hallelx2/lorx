"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect } from "react";
import { NAV_LABEL, SECTIONS, docPath, docsHomePath } from "../nav";

const ICONS: Record<string, string> = {
  "get-started": "M6.6 5.6v4.8L10.4 8Z",
  ci: "M5.2 4h2.3a1.5 1.5 0 0 1 1.5 1.5v1A1.5 1.5 0 0 0 10.5 8h.3M5.2 12h2.3A1.5 1.5 0 0 0 9 10.5v-1",
  bit: "m4.6 6.4 2 1.6-2 1.6M8.2 10h3.2",
  "change-requests": "M4 5.1v5.8M12 10.9V6.5A1.5 1.5 0 0 0 10.5 5H7.8m1.4-1.6L7.6 5l1.6 1.6",
  account: "M2.8 13.6c.6-2.6 2.7-4 5.2-4s4.6 1.4 5.2 4",
  api: "M2.3 2.3h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1zM2.3 9.1h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1z",
  agents: "M2.3 2.3h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1zM2.3 9.1h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1z",
  more: "M2.3 2.3h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1zM2.3 9.1h4.6v4.6H2.3zm6.8 0h4.6v4.6H9.1z",
};

function Icon({ id }: { id: string }) {
  if (id === "get-started") {
    return (
      <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="8" cy="8" r="5.8" />
        <path d="M6.6 5.6v4.8L10.4 8Z" />
      </svg>
    );
  }
  if (id === "ci") {
    return (
      <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="3.6" cy="4" r="1.6" />
        <circle cx="3.6" cy="12" r="1.6" />
        <circle cx="12.4" cy="8" r="1.6" />
        <path d="M5.2 4h2.3a1.5 1.5 0 0 1 1.5 1.5v1A1.5 1.5 0 0 0 10.5 8h.3M5.2 12h2.3A1.5 1.5 0 0 0 9 10.5v-1" />
      </svg>
    );
  }
  if (id === "bit") {
    return (
      <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
        <rect x="1.8" y="2.8" width="12.4" height="10.4" rx="1.2" />
        <path d="m4.6 6.4 2 1.6-2 1.6M8.2 10h3.2" />
      </svg>
    );
  }
  if (id === "change-requests") {
    return (
      <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="4" cy="3.6" r="1.5" />
        <circle cx="4" cy="12.4" r="1.5" />
        <circle cx="12" cy="12.4" r="1.5" />
        <path d="M4 5.1v5.8M12 10.9V6.5A1.5 1.5 0 0 0 10.5 5H7.8m1.4-1.6L7.6 5l1.6 1.6" />
      </svg>
    );
  }
  if (id === "account") {
    return (
      <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="8" cy="5.6" r="2.6" />
        <path d="M2.8 13.6c.6-2.6 2.7-4 5.2-4s4.6 1.4 5.2 4" />
      </svg>
    );
  }
  return (
    <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2">
      <rect x="2.3" y="2.3" width="4.6" height="4.6" rx=".8" />
      <rect x="9.1" y="2.3" width="4.6" height="4.6" rx=".8" />
      <rect x="2.3" y="9.1" width="4.6" height="4.6" rx=".8" />
      <rect x="9.1" y="9.1" width="4.6" height="4.6" rx=".8" />
    </svg>
  );
}

export function DocsSidebar({ titles, current, base = "/docs" }: { titles: Record<string, string>; current?: string; base?: string }) {
  const pathname = usePathname();
  const home = docsHomePath(base);
  const here = current ?? pathname;

  useEffect(() => {
    try {
      if (localStorage.getItem("lorx-docs-sidebar") === "1") document.documentElement.classList.add("sb-c");
    } catch {}
    const sync = () => {
      const collapsed = document.documentElement.classList.contains("sb-c");
      document.querySelectorAll<HTMLButtonElement>("[data-sb-toggle]").forEach((b) => {
        b.setAttribute("aria-expanded", collapsed ? "false" : "true");
        const t = collapsed ? "Expand sidebar" : "Collapse sidebar";
        b.setAttribute("aria-label", t);
        b.title = `${t} (Ctrl+\\)`;
      });
    };
    const toggle = () => {
      document.documentElement.classList.toggle("sb-c");
      try {
        localStorage.setItem("lorx-docs-sidebar", document.documentElement.classList.contains("sb-c") ? "1" : "0");
      } catch {}
      sync();
    };
    const buttons = Array.from(document.querySelectorAll("[data-sb-toggle]"));
    buttons.forEach((b) => b.addEventListener("click", toggle));
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "\\") {
        e.preventDefault();
        toggle();
      }
    };
    document.addEventListener("keydown", onKey);
    sync();
    return () => {
      buttons.forEach((b) => b.removeEventListener("click", toggle));
      document.removeEventListener("keydown", onKey);
    };
  }, []);

  const tree = (
    <div className="sb">
      <div className="sb-top">
        <Link className={`sb-home${here === home ? " on" : ""}`} href={home} aria-current={here === home ? "page" : undefined} title="Overview" data-tip="Overview">
          <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
            <path d="M2.5 7.2 8 2.8l5.5 4.4V13a.5.5 0 0 1-.5.5H10V9.8H6v3.7H3a.5.5 0 0 1-.5-.5Z" />
          </svg>
          <span>Overview</span>
        </Link>
        <button type="button" className="sb-toggle" data-sb-toggle aria-expanded="true" aria-label="Collapse sidebar" title="Collapse sidebar">
          <svg viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round">
            <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
            <path d="M6 2.5v11" />
            <path className="sb-chev" d="M10.6 6.2 8.8 8l1.8 1.8" />
          </svg>
        </button>
      </div>
      <nav className="sb-nav" aria-label="Docs">
        {SECTIONS.map((s) => {
          const first = docPath(s.id, s.pages[0], base);
          const on = s.pages.some((p) => docPath(s.id, p, base) === here);
          return (
            <div className={`sb-sec${on ? " has-on" : ""}`} key={s.id}>
              <p className="sb-h">
                <Link className="sb-hi" href={first} title={s.title} aria-label={s.title} data-tip={s.title}>
                  <Icon id={s.id} />
                </Link>
                <span className="sb-ht">{s.title}</span>
              </p>
              <ul className="sb-tree">
                {s.pages.map((p) => {
                  const href = docPath(s.id, p, base);
                  return (
                    <li key={p} className={href === here ? "on" : undefined}>
                      <Link href={href} aria-current={href === here ? "page" : undefined}>
                        {NAV_LABEL[`${s.id}/${p}`] ?? titles[`${s.id}/${p}`] ?? p}
                      </Link>
                    </li>
                  );
                })}
              </ul>
            </div>
          );
        })}
      </nav>
    </div>
  );

  return (
    <>
      <aside className="dx-side" aria-label="Docs navigation">
        {tree}
      </aside>
      <details className="ds-mobile">
        <summary>
          <span className="ds-mk">
            <svg className="sb-ico" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.2">
              <path d="M2.5 7.2 8 2.8l5.5 4.4V13a.5.5 0 0 1-.5.5H10V9.8H6v3.7H3a.5.5 0 0 1-.5-.5Z" />
            </svg>
          </span>
          <span>Docs</span>
          <b>{here === home ? "Docs home" : "In the docs"}</b>
          <i aria-hidden="true" />
        </summary>
        {tree}
      </details>
    </>
  );
}

void ICONS;
