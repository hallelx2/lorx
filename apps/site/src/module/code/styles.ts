// Styles for the parts of the repository pages the design has no screen for (history, one
// commit, branches, blame, the file header's states). Built only from the design's tokens and
// patterns in app.css (.box, .rows, .crow, .diff), so they read as the same product.
const css = String.raw`
  span.add { color: oklch(0.55 0.15 152); } html[data-theme="dark"] span.add { color: oklch(0.75 0.15 152); }
  .lastc > svg { width: 18px; height: 18px; color: var(--muted); justify-self: center; }
  .refs .status { position: static; font-weight: 500; font-size: 13.5px; }
  .meta-side li > svg { width: 15px; height: 15px; flex: none; color: var(--muted); }
  .meta-side li code { font-size: 12.5px; overflow-wrap: anywhere; }
  .meta-side li .muted { margin-left: auto; font-size: 12.5px; }
  .code-empty { padding: 40px 20px; text-align: center; color: var(--muted); font-size: 14.5px; }
  .code-empty b { display: block; margin-bottom: 4px; color: var(--fg); font-size: 16px; }
  .code-empty .btn { margin-top: 14px; }
  .code-img { display: grid; place-items: center; padding: 28px 20px; background: var(--sub); border-radius: 0 0 20px 20px; }
  .code-img img { max-width: 100%; max-height: 70vh; border-radius: 8px; box-shadow: 0 0 0 1px var(--line); background: repeating-conic-gradient(var(--tint) 0 25%, transparent 0 50%) 0 0 / 16px 16px; }
  .file-h .fh-l { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .file-h .fh-l b { color: var(--fg); }
  .seg2 a { height: 28px; padding: 0 12px; border-radius: 999px; font-size: 13px; color: var(--muted); display: inline-flex; align-items: center; gap: 6px; }
  .seg2 a:hover { color: var(--fg); }
  .code td.ln a { color: inherit; }
  .code td.ln a:hover { color: var(--fg); opacity: 1; }
  .code tr:target td, .code tr.hl td { background: var(--sub); }
  .code tr.hl td.ln { box-shadow: inset 2px 0 0 var(--fg); }
  .blame td.bl { width: 1%; min-width: 280px; max-width: 360px; padding: 0 12px 0 16px; border-right: 1px solid var(--line); font-family: var(--font); font-size: 12.5px; white-space: nowrap; vertical-align: top; }
  .blame tr.bstart td { border-top: 1px solid var(--line); }
  .blame tr.bstart:first-child td { border-top: 0; }
  .blame .bl-in { display: grid; grid-template-columns: 72px minmax(0, 1fr); gap: 10px; align-items: baseline; padding: 2px 0; }
  .blame .bl-in time { color: var(--muted); }
  .blame .bl-in a { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .blame .bl-in a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .blame .bl-in small { grid-column: 2; color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; }
  .ch-day { margin: 22px 0 10px; font-size: 13px; font-weight: 600; color: var(--muted); display: flex; align-items: center; gap: 8px; }
  .ch-day:first-child { margin-top: 0; }
  .ch-day svg { width: 15px; height: 15px; }
  .crow2 { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 16px; align-items: center; padding: 12px 20px; font-size: 14px; }
  .crow2 .t { min-width: 0; }
  .crow2 .t > a { font-weight: 600; overflow-wrap: anywhere; }
  .crow2 .t > a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .crow2 small { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-top: 3px; color: var(--muted); font-size: 12.5px; }
  .crow2 .r { display: flex; align-items: center; gap: 6px; }
  .crow2 .r code, .sha-btn { font: 500 12.5px var(--mono); }
  .sha-btn { display: inline-flex; align-items: center; height: 28px; padding: 0 10px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line); }
  .sha-btn:hover { background: var(--tint); }
  .vbadge { display: inline-flex; align-items: center; gap: 4px; height: 20px; padding: 0 8px; border-radius: 999px; font-size: 11.5px; font-weight: 600; color: var(--accent-text); box-shadow: inset 0 0 0 1px var(--line); }
  .vbadge svg { width: 12px; height: 12px; }
  .vbadge.no { color: var(--muted); }
  .pager { display: flex; justify-content: center; gap: 8px; margin-top: 20px; }
  .chead { padding: 20px 22px; display: grid; gap: 10px; }
  .chead h1 { font-size: 21px; line-height: 1.3; font-weight: 650; letter-spacing: -0.01em; overflow-wrap: anywhere; }
  .chead pre { white-space: pre-wrap; font: 400 13.5px/1.6 var(--mono); color: var(--ink-2); overflow-wrap: anywhere; }
  .chead .who { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13.5px; color: var(--muted); }
  .chead .who b { color: var(--fg); font-weight: 600; }
  .cmeta { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; padding: 12px 22px; border-top: 1px solid var(--line); background: var(--sub); border-radius: 0 0 20px 20px; font-size: 13px; color: var(--muted); }
  .chead .who svg { width: 16px; height: 16px; color: var(--muted); }
  .cmeta svg { width: 15px; height: 15px; vertical-align: -3px; }
  .cmeta .r a { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .cmeta code { font-size: 12.5px; color: var(--fg); }
  .cmeta a:hover { color: var(--fg); }
  .cmeta .r { margin-left: auto; display: flex; gap: 14px; align-items: center; }
  .dstat { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin: 22px 0 14px; font-size: 14px; }
  .dstat .add, .dstat .bad-t { font: 600 13px var(--mono); }
  .ftoc { margin-bottom: 16px; }
  .ftoc a { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; gap: 12px; align-items: center; padding: 9px 20px; font-size: 13px; }
  .ftoc a:hover { background: var(--sub); }
  .ftoc svg { width: 15px; height: 15px; color: var(--muted); }
  .ftoc .p { font: 500 12.5px var(--mono); overflow-wrap: anywhere; }
  .ftoc .ch { font: 500 12px var(--mono); white-space: nowrap; }
  .ftoc .st { font-size: 11.5px; color: var(--muted); margin-left: 8px; }
  .diff { scroll-margin-top: 80px; }
  .diff-h .fn { overflow-wrap: anywhere; }
  .diff-h .fn a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .diff-h .lb { height: 20px; font-size: 11px; }
  .diff-note-p { padding: 18px 20px; font-size: 13.5px; color: var(--muted); }
  .diff-b td.t { width: 100%; }
  .diff-b .nonl { color: var(--muted); font-style: italic; }
  .brow { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; gap: 12px; align-items: center; padding: 12px 20px; font-size: 14px; }
  .brow > svg { width: 16px; height: 16px; color: var(--muted); }
  .brow .n { min-width: 0; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .brow .n a { font: 600 13.5px var(--mono); overflow-wrap: anywhere; }
  .brow .n a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .brow small { display: block; color: var(--muted); font-size: 12.5px; margin-top: 2px; }
  .brow .r { display: flex; align-items: center; gap: 8px; }
  .bfilter { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; margin: 18px 0 14px; }
  .bfilter .search { flex: 1; min-width: 220px; max-width: 360px; }
  .clone-in { display: flex; gap: 8px; margin-top: 8px; }
  .clone-in .inp { height: 36px; font-size: 12.5px; }
  .ref-note { font-size: 12.5px; color: var(--muted); margin-top: 8px; }
  @media (max-width: 760px) {
    .blame td.bl { min-width: 160px; }
    .blame .bl-in { grid-template-columns: minmax(0, 1fr); }
    .blame .bl-in time { display: none; }
    .blame .bl-in small { grid-column: 1; }
    .frow { grid-template-columns: 18px minmax(0, 1fr) 80px; }
    .frow .msg { display: none; }
  }
`;
export default css;
