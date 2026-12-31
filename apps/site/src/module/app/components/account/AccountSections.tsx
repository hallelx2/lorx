"use client";
// The account screen's menu and its sections, one shown at a time by the URL's hash (#account,
// #tokens, #security). Sections are rendered on the server and handed in; which one shows is
// state here, so a server refresh after a change keeps the section the person is on.
import { useEffect, useState } from "react";
import { ScrollNav } from "@/module/app/components/ScrollNav";

const NAV = [
  ["account", "Account"],
  ["tokens", "Tokens and SSH keys"],
  ["security", "Sign-in and security"],
] as const;
export type SectionId = (typeof NAV)[number][0];

/** Addresses the old sections had. */
const WAS: Record<string, SectionId> = { profile: "account", keys: "tokens" };

const fromHash = (): SectionId => {
  const h = location.hash.slice(1);
  return NAV.find(([id]) => id === h)?.[0] ?? WAS[h] ?? "account";
};

export function AccountSections({ sections }: { sections: Record<SectionId, React.ReactNode> }) {
  const [current, setCurrent] = useState<SectionId>("account");
  useEffect(() => {
    const onHash = () => setCurrent(fromHash());
    onHash();
    addEventListener("hashchange", onHash);
    return () => removeEventListener("hashchange", onHash);
  }, []);
  const go = (e: React.MouseEvent, id: SectionId) => {
    e.preventDefault();
    history.replaceState(history.state, "", `#${id}`);
    setCurrent(id);
    scrollTo({ top: 0 });
  };
  return (
    <div className="setgrid">
      <ScrollNav current={current} className="snav" aria-label="Account settings" data-nav-acct="">
        {NAV.map(([id, label]) => (
          <a key={id} href={`#${id}`} data-p={id} className={current === id ? "on" : undefined} aria-current={current === id ? "page" : undefined} onClick={(e) => go(e, id)}>
            {label}
          </a>
        ))}
      </ScrollNav>
      <div>
        {NAV.map(([id]) => (
          <section className="stack" id={id} key={id} hidden={current !== id} data-od-id={`settings-${id}`}>
            {sections[id]}
          </section>
        ))}
      </div>
    </div>
  );
}
