"use client";
// "On this page": the README's sections, following the one being read.
import { useEffect, useState } from "react";

type Entry = { id: string; text: string; depth: number };

export function Outline({ entries }: { entries: Entry[] }) {
  const [on, setOn] = useState(entries[0]?.id);
  useEffect(() => {
    const heads = entries.map((e) => document.getElementById(e.id)).filter((h): h is HTMLElement => !!h);
    if (!heads.length) return;
    let frame = 0;
    const read = () => {
      frame = 0;
      const past = heads.filter((h) => h.getBoundingClientRect().top < 140);
      setOn((past[past.length - 1] ?? heads[0]).id);
    };
    const onScroll = () => {
      frame ||= requestAnimationFrame(read);
    };
    read();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      window.removeEventListener("scroll", onScroll);
      cancelAnimationFrame(frame);
    };
  }, [entries]);
  return (
    <aside className="rd-outline" aria-label="On this page">
      <p className="eyebrow">On this page</p>
      <ul>
        {entries.map((e) => (
          <li key={e.id} className={`d${e.depth}${on === e.id ? " on" : ""}`}>
            <a href={`#${e.id}`} aria-current={on === e.id ? "location" : undefined}>
              {e.text}
            </a>
          </li>
        ))}
      </ul>
    </aside>
  );
}
