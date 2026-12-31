// Styles for the parts of the repository pages the design has no screen for (one commit, blame,
// images), built from the design's tokens.
const css = String.raw`
  .add { color: var(--green-deep); }
  .refs .status { position: static; font-weight: 500; font-size: 13.5px; }
  .meta-side li > svg { width: 15px; height: 15px; flex: none; color: var(--muted); }
  .meta-side li code { font-size: 12.5px; overflow-wrap: anywhere; }
  .meta-side li .muted { margin-left: auto; font-size: 12.5px; }
  .code-img { display: grid; place-items: center; padding: 28px 20px; background: var(--sub);  }
  .code-img img { max-width: 100%; max-height: 70vh;  box-shadow: 0 0 0 1px var(--line); background: repeating-conic-gradient(var(--tint) 0 25%, transparent 0 50%) 0 0 / 16px 16px; }
  .blame td.bl { width: 1%; min-width: 280px; max-width: 360px; padding: 0 12px 0 16px; border-right: 1px solid var(--line); font-family: var(--font); font-size: 12.5px; white-space: nowrap; vertical-align: top; }
  .blame tr.bstart td { border-top: 1px solid var(--line); }
  .blame tr.bstart:first-child td { border-top: 0; }
  .blame .bl-in { display: grid; grid-template-columns: 72px minmax(0, 1fr); gap: 10px; align-items: baseline; padding: 2px 0; }
  .blame .bl-in time { color: var(--muted); }
  .blame .bl-in a { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .blame .bl-in a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .blame .bl-in small { grid-column: 2; color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; }
  .chead { padding: 20px 22px; display: grid; gap: 10px; }
  .chead pre { white-space: pre-wrap; font: 400 13.5px/1.6 var(--mono); color: var(--ink-2); overflow-wrap: anywhere; }
  .chead .who { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13.5px; color: var(--muted); }
  .chead .who b { color: var(--fg); font-weight: 500; }
  .cmeta { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; padding: 12px 22px; border-top: 1px solid var(--line); background: var(--sub);  font-size: 13px; color: var(--muted); }
  .chead .who svg { width: 16px; height: 16px; color: var(--muted); }
  .cmeta svg { width: 15px; height: 15px; vertical-align: -3px; }
  .cmeta .r a { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .cmeta code { font-size: 12.5px; color: var(--fg); }
  .cmeta a:hover { color: var(--fg); }
  .cmeta .r { margin-left: auto; display: flex; gap: 14px; align-items: center; }
  .dstat { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin: 22px 0 14px; font-size: 14px; }
  .dstat .add, .dstat .bad-t { font: 500 13px var(--mono); }
  .ftoc { margin-bottom: 16px; }
  .ftoc a { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; gap: 12px; align-items: center; padding: 9px 20px; font-size: 13px; }
  .ftoc a:hover { background: var(--sub); }
  .ftoc svg { width: 15px; height: 15px; color: var(--muted); }
  .ftoc .p { font: 500 12.5px var(--mono); overflow-wrap: anywhere; }
  .ftoc .ch { font: 500 12px var(--mono); white-space: nowrap; }
  .ftoc .how { font-size: 11.5px; color: var(--muted); margin-left: 8px; }
  .diff-h .fn a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .diff-h .lb { height: 20px; font-size: 11px; }
  .diff-note-p { padding: 18px 20px; font-size: 13.5px; color: var(--muted); }
  .diff-b td.t { width: 100%; }
  .diff-b .nonl { color: var(--muted); font-style: italic; }
  @media (max-width: 760px) {
    .blame td.bl { min-width: 160px; }
    .blame .bl-in { grid-template-columns: minmax(0, 1fr); }
    .blame .bl-in time { display: none; }
    .blame .bl-in small { grid-column: 1; }
  }
`;
export default css;
