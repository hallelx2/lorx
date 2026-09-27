"use client";

// The account screen's left nav and its sections, one shown at a time by the URL's hash
// (#profile, #keys, #tokens, #security, …), as in the design. Sections are rendered on the
// server and handed in; which one shows is state here, so a server refresh after a change keeps
// the section the person is on.

import { useEffect, useState } from "react";
import Link from "next/link";

export type SectionId = "profile" | "appearance" | "notifications" | "keys" | "tokens" | "security";

const NAV: [group: string, items: [SectionId, icon: string, label: string][]][] = [
  [
    "You",
    [
      ["profile", "i-users", "Profile"],
      ["appearance", "d-gear", "Appearance"],
      ["notifications", "d-bell", "Notifications"],
    ],
  ],
  [
    "Access",
    [
      ["keys", "d-key", "SSH and signing keys"],
      ["tokens", "d-lock", "Access tokens"],
      ["security", "d-shield", "Security and sessions"],
    ],
  ],
];

const IDS = NAV.flatMap(([, items]) => items.map(([id]) => id));
const fromHash = (): SectionId => {
  const h = location.hash.slice(1) as SectionId;
  return IDS.includes(h) ? h : "profile";
};

export function AccountSections({ sections }: { sections: Record<SectionId, React.ReactNode> }) {
  const [current, setCurrent] = useState<SectionId>("profile");

  useEffect(() => {
    setCurrent(fromHash());
    const onHash = () => setCurrent(fromHash());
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
    <div className="split-l">
      <nav className="snav sticky" aria-label="Account settings" data-nav-acct="">
        {NAV.map(([group, items]) => [
          <div className="grp" key={group}>
            {group}
          </div>,
          ...items.map(([id, icon, label]) => (
            <a key={id} href={`#${id}`} data-p={id} aria-current={current === id ? "page" : undefined} onClick={(e) => go(e, id)}>
              <svg aria-hidden="true">
                <use href={`#${icon}`} />
              </svg>
              {label}
            </a>
          )),
        ])}
        {/* Pages of their own, beside the sections. */}
        <div className="grp">CI</div>
        <Link href="/settings/runners" data-p="runners">
          <svg aria-hidden="true">
            <use href="#i-runner" />
          </svg>
          Runners
        </Link>
      </nav>
      <div style={{ minWidth: 0 }}>
        {IDS.map((id) => (
          <section className="panel-sec" id={id} key={id} hidden={current !== id} data-od-id={`settings-${id}`}>
            {sections[id]}
          </section>
        ))}
      </div>
    </div>
  );
}
