"use client";
// The design's underline tabs (.utabs), owning their own state so a server re-render (live
// refresh) keeps the tab the person is on. With `hash`, the tab follows the URL's hash
// (#files, #commits), as the design's change request page does.
import { useEffect, useState } from "react";

type Tab = { id: string; label: React.ReactNode; panel: React.ReactNode };

type Props = { tabs: Tab[]; hash?: boolean; className?: string; style?: React.CSSProperties; after?: React.ReactNode; panelClass?: string; odId?: string };

export function Tabs({ tabs, hash, className = "", style, after, panelClass, odId }: Props) {
  const [cur, setCur] = useState(tabs[0]?.id);

  useEffect(() => {
    if (!hash) return;
    const fromHash = () => {
      const want = location.hash.slice(1).split(":")[0];
      if (tabs.some((t) => t.id === want)) setCur(want);
    };
    fromHash();
    window.addEventListener("hashchange", fromHash);
    return () => window.removeEventListener("hashchange", fromHash);
    // The tab ids are fixed for a page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hash]);

  const pick = (id: string) => {
    setCur(id);
    if (hash) history.replaceState(history.state, "", `${location.pathname}${location.search}#${id}`);
  };

  return (
    <>
      <div className={`utabs ${className}`} role="tablist" style={style} data-od-id={odId}>
        {tabs.map((t) => (
          <button key={t.id} type="button" role="tab" id={`tab-${t.id}`} aria-selected={cur === t.id} aria-controls={`p-${t.id}`} onClick={() => pick(t.id)}>
            {t.label}
          </button>
        ))}
        {after}
      </div>
      {tabs.map((t) => (
        <section key={t.id} id={`p-${t.id}`} role="tabpanel" aria-labelledby={`tab-${t.id}`} className={panelClass} hidden={cur !== t.id}>
          {t.panel}
        </section>
      ))}
    </>
  );
}
