// The dashboard design's icons (16 px grid, 1.25 stroke), one entry per glyph it draws.
const GLYPHS = {
  chevD: (
    <>
      <path d="m4.5 6.5 3.5 3.5 3.5-3.5"/>
    </>
  ),
  panel: (
    <>
      <rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M6 2.5v11M10.6 6.2 8.8 8l1.8 1.8"/>
    </>
  ),
  search: (
    <>
      <circle cx="7" cy="7" r="4.2"/><path d="m10.2 10.2 3.3 3.3"/>
    </>
  ),
  plus: (
    <>
      <path d="M8 3v10M3 8h10"/>
    </>
  ),
  bell: (
    <>
      <path d="M4 11V7a4 4 0 0 1 8 0v4l1 1.5H3ZM6.5 13.5a1.5 1.5 0 0 0 3 0"/>
    </>
  ),
  home: (
    <>
      <path d="M2.5 7.2 8 2.8l5.5 4.4V13a.5.5 0 0 1-.5.5H10V9.8H6v3.7H3a.5.5 0 0 1-.5-.5Z"/>
    </>
  ),
  inbox: (
    <>
      <path d="M2.5 9.5 4 3.5h8l1.5 6V13a.5.5 0 0 1-.5.5H3a.5.5 0 0 1-.5-.5Z"/><path d="M2.5 9.5h3.2l.8 1.5h3l.8-1.5h3.2"/>
    </>
  ),
  runs: (
    <>
      <circle cx="3.6" cy="4" r="1.6"/><circle cx="3.6" cy="12" r="1.6"/><circle cx="12.4" cy="8" r="1.6"/><path d="M5.2 4h2.3A1.5 1.5 0 0 1 9 5.5v1A1.5 1.5 0 0 0 10.5 8h.3M5.2 12h2.3A1.5 1.5 0 0 0 9 10.5v-1"/>
    </>
  ),
  runner: (
    <>
      <rect x="2.5" y="2.5" width="11" height="4.5" rx=".8"/><rect x="2.5" y="9" width="11" height="4.5" rx=".8"/><path d="M5 4.75h.01M5 11.25h.01"/>
    </>
  ),
  plug: (
    <>
      <path d="M6 2.5v3M10 2.5v3M4.5 5.5h7v2.5a3.5 3.5 0 0 1-7 0ZM8 11.5v2"/>
    </>
  ),
  gear: (
    <>
      <circle cx="8" cy="8" r="2"/><path d="M8 1.8v1.6M8 12.6v1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M1.8 8h1.6M12.6 8h1.6M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1"/>
    </>
  ),
  copy: (
    <>
      <rect x="5.5" y="5.5" width="8" height="8" rx="1"/><path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/>
    </>
  ),
  key: (
    <>
      <circle cx="5.5" cy="10.5" r="2.8"/><path d="m7.5 8.5 5.5-5.5M11 5l1.5 1.5M9.5 6.5 11 8"/>
    </>
  ),
  term: (
    <>
      <rect x="2" y="3" width="12" height="10" rx="1"/><path d="m4.5 6 2 2-2 2M8 10.5h3.5"/>
    </>
  ),
  file: (
    <>
      <path d="M4 2.5h5l3 3V13a.5.5 0 0 1-.5.5h-7.5A.5.5 0 0 1 3.5 13V3a.5.5 0 0 1 .5-.5ZM9 2.5v3h3"/>
    </>
  ),
  issue: (
    <>
      <path d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2Z"/><path d="M5.5 7l1.5 1.5 3-3"/>
    </>
  ),
  cr: (
    <>
      <circle cx="4" cy="3.5" r="1.5"/><circle cx="4" cy="12.5" r="1.5"/><circle cx="12" cy="12.5" r="1.5"/><path d="M4 5v6M12 11V6.5A2 2 0 0 0 10 4.5H7.5M9 3 7.5 4.5 9 6"/>
    </>
  ),
  shield: (
    <>
      <path d="M8 1.8 13 3.8v4c0 3-2.2 5.3-5 6.4-2.8-1.1-5-3.4-5-6.4v-4Z"/>
    </>
  ),
  branch: (
    <>
      <circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="5" r="1.5"/><path d="M4.5 5v6M11.5 6.5c0 3-7 2-7 4.5"/>
    </>
  ),
  folder: (
    <>
      <path d="M2.5 4.5a1 1 0 0 1 1-1h3l1.3 1.5h4.7a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1Z"/>
    </>
  ),
  commit: (
    <>
      <circle cx="8" cy="8" r="2.4"/><path d="M1.8 8h3.8M10.4 8h3.8"/>
    </>
  ),
  check: (
    <>
      <path d="m3.5 8.5 3 3 6-7"/>
    </>
  ),
  chevR: (
    <>
      <path d="m6 4 4 4-4 4"/>
    </>
  ),
  github: (
    <>
      <path d="M8 1.8a6.2 6.2 0 0 0-2 12.1c.3 0 .4-.1.4-.3v-1.1c-1.7.4-2.1-.8-2.1-.8-.3-.7-.7-.9-.7-.9-.6-.4 0-.4 0-.4.6 0 1 .6 1 .6.5.9 1.4.7 1.8.5 0-.4.2-.7.4-.8-1.4-.2-2.8-.7-2.8-3 0-.7.2-1.2.6-1.6 0-.2-.3-.8.1-1.7 0 0 .5-.2 1.7.6a5.8 5.8 0 0 1 3.1 0c1.2-.8 1.7-.6 1.7-.6.3.9.1 1.5.1 1.7.4.4.6 1 .6 1.6 0 2.4-1.4 2.9-2.8 3 .2.2.4.6.4 1.1v1.7c0 .2.1.3.4.3A6.2 6.2 0 0 0 8 1.8Z"/>
    </>
  ),
  google: (
    <>
      <path d="M13.9 8.1H8.2M13.9 8.1a5.9 5.9 0 1 1-1.8-4.3"/>
    </>
  ),
  bot: (
    <>
      <rect x="3" y="5" width="10" height="8" rx="2"/><path d="M8 2.5V5M6 8.8h.01M10 8.8h.01M6.3 11h3.4"/>
    </>
  ),
  clock: (
    <>
      <circle cx="8" cy="8" r="5.6"/><path d="M8 4.8V8l2.2 1.4"/>
    </>
  ),
  menu: (
    <>
      <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11"/>
    </>
  ),
  rerun: (
    <>
      <path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3"/>
    </>
  ),
  dots: (
    <>
      <path d="M3.5 8h.01M8 8h.01M12.5 8h.01" strokeWidth="2"/>
    </>
  ),
  book: (
    <>
      <path d="M3.5 13V3.5a1 1 0 0 1 1-1h8v9h-8a1 1 0 0 0-1 1 1 1 0 0 0 1 1h8"/>
    </>
  ),
  lock: (
    <>
      <rect x="3.5" y="7" width="9" height="6.5" rx="1"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/>
    </>
  ),
  bolt: (
    <>
      <path d="M9 1.8 3.5 9h4L7 14.2 12.5 7h-4Z"/>
    </>
  ),
  webhook: (
    <>
      <circle cx="5" cy="11" r="2"/><circle cx="11" cy="11" r="2"/><circle cx="8" cy="4.5" r="2"/><path d="M7 6.2 5.6 9.2M9 6.2l1.4 3M7 11h2"/>
    </>
  ),
  x: (
    <>
      <path d="m4 4 8 8M12 4l-8 8"/>
    </>
  ),
  merge: (
    <>
      <circle cx="4" cy="3.5" r="1.5"/><circle cx="4" cy="12.5" r="1.5"/><circle cx="12" cy="8.5" r="1.5"/><path d="M4 5v6M4 5c0 2.5 2.5 3.5 6.5 3.5"/>
    </>
  ),
  user: (
    <>
      <circle cx="8" cy="5" r="2.5"/><path d="M3 13.5c.4-2.8 2.4-4.3 5-4.3s4.6 1.5 5 4.3"/>
    </>
  ),
  logout: (
    <>
      <path d="M9.5 2.5H12a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H9.5M6.5 10.8 3.7 8l2.8-2.8M3.7 8h6"/>
    </>
  ),
  stop: (
    <>
      <rect x="4.5" y="4.5" width="7" height="7"/>
    </>
  ),
  trash: (
    <>
      <path d="M3 4.5h10M6.2 4.5V3h3.6v1.5M4.3 4.5l.6 9h6.2l.6-9M6.8 7v4M9.2 7v4"/>
    </>
  ),
  chat: (
    <>
      <path d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2Z"/>
    </>
  ),
  edit: (
    <>
      <path d="M2.8 13.2h2.6l7.4-7.4-2.6-2.6-7.4 7.4ZM8.8 4.6l2.6 2.6"/>
    </>
  ),
  info: (
    <>
      <circle cx="8" cy="8" r="5.6"/><path d="M8 7.4v3.4M8 5.2h.01"/>
    </>
  ),
  warn: (
    <>
      <path d="M8 2.5 14 13H2ZM8 6.5v3M8 11.2h.01"/>
    </>
  ),
  bulb: (
    <>
      <path d="M6 11.5h4M6.5 13.5h3M8 2.5a4 4 0 0 0-2.4 7.2c.3.3.4.8.4 1.3h4c0-.5.1-1 .4-1.3A4 4 0 0 0 8 2.5Z"/>
    </>
  ),
  link: (
    <>
      <path d="M6.7 9.3a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.6.6M9.3 6.7a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.6-.6"/>
    </>
  ),
  tag: (
    <>
      <path d="M2.5 8.2V3h5.2l5.8 5.8-5.2 5.2ZM5.4 5.6h.01"/>
    </>
  ),
  download: (
    <>
      <path d="M8 2.8v7.4M5 7.4l3 3 3-3M3 13.2h10"/>
    </>
  ),
} as const;

export type Glyph = keyof typeof GLYPHS;

export function Ico({ n, className, size, title }: { n: Glyph; className?: string; size?: number; title?: string }) {
  return (
    <svg
      className={className ? `ico ${className}` : "ico"}
      viewBox="0 0 16 16"
      {...(title ? { role: "img", "aria-label": title } : { "aria-hidden": true })}
      style={size ? { width: size, height: size } : undefined}
    >
      {GLYPHS[n]}
    </svg>
  );
}
