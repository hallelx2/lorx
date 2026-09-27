// What the live CR screens show that the design's mock pages never needed: state tabs as links,
// a pager, error rows, the merge box's message fields, inline comment threads in the diff, the
// revision picker and the conflict editor. Written with the design's tokens and scale, next to
// the design's own page CSS (styles/change-request*.ts, compare.ts), which is used unchanged.
const css = String.raw`
  .box-h .utabs a.cr-tab { display: inline-flex; align-items: center; gap: 8px; height: 52px; font-size: 14px; color: var(--muted); position: relative; white-space: nowrap; }
  .box-h .utabs a.cr-tab svg { width: 16px; height: 16px; }
  .box-h .utabs a.cr-tab[aria-selected="true"] { color: var(--fg); font-weight: 600; }
  .box-h .utabs a.cr-tab[aria-selected="true"]::after { content: ''; position: absolute; left: 0; right: 0; bottom: -1px; height: 2px; background: var(--fg); border-radius: 2px; }
  .box-h .utabs { overflow-x: auto; }
  .box-h .r { margin-left: auto; }
  .refs .status { position: static; font-weight: 500; font-size: 13.5px; }
  .refs .status svg { width: 16px; height: 16px; }
  .meta-side li > svg { width: 15px; height: 15px; flex: none; color: var(--muted); }
  .meta-side li code { overflow-wrap: anywhere; }
  .cr-pager { display: flex; align-items: center; gap: 8px; padding: 12px 20px; border-top: 1px solid var(--line); }
  .menu .mi[aria-current="true"] { font-weight: 600; }
  .cmt-b h1, .cmt-b h2, .cmt-b h3, .cmt-b h4 { margin: 14px 0 6px; font-weight: 650; line-height: 1.3; }
  .cmt-b h1 { font-size: 20px; } .cmt-b h2 { font-size: 17px; } .cmt-b h3, .cmt-b h4 { font-size: 15px; }
  .cmt-b > :first-child { margin-top: 0; }
  .cmt-b ol { padding-left: 20px; list-style: decimal; }
  .cmt-b blockquote { margin-top: 10px; padding-left: 12px; border-left: 3px solid var(--line); color: var(--muted); }
  .cmt-b table { margin-top: 10px; border-collapse: collapse; font-size: 13.5px; }
  .cmt-b th, .cmt-b td { padding: 4px 10px; box-shadow: inset 0 0 0 .5px var(--line); }
  .cmt-b input[type="checkbox"] { margin-right: 6px; }
  .cmt-b pre + p, .cmt-b p + pre, .cmt-b ol + p, .cmt-b p + ol { margin-top: 10px; }
  .cmt-h .when { color: var(--muted); }
  .cmt-h .lb { margin-left: 2px; }
  .cmt.resolved-t .cmt-b { opacity: .75; }
  .cmt-anchor { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 8px 16px; border-bottom: 1px solid var(--line); font-size: 12.5px; color: var(--muted); }
  .cmt-anchor svg, .cmt-h > svg { width: 15px; height: 15px; flex: none; color: var(--muted); }
  .cmt-h > svg.ok { color: var(--accent-text); } .cmt-h > svg.bad { color: var(--bad); }
  .cmt-anchor code { font: 600 12px var(--mono); color: var(--fg); }
  .cmt-reply { border-top: 1px solid var(--line); }
  .cmt-reply .cmt-h { background: none; border-bottom: 0; height: 38px; }
  .cmt-reply .cmt-b { padding-top: 0; }
  .cmt-f { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; padding: 10px 12px; border-top: 1px solid var(--line); background: var(--sub); }
  .cmt-f .inp { flex: 1; min-width: 180px; height: 34px; }
  .cmt-f .r { margin-left: auto; display: flex; gap: 6px; }
  .cmt-edit { display: grid; gap: 8px; padding: 12px 16px; }
  .cr-err { display: flex; align-items: flex-start; gap: 10px; padding: 12px 16px; border-radius: 12px; background: var(--del-bg); color: var(--fg); font-size: 13.5px; line-height: 1.5; }
  .cr-err svg { width: 16px; height: 16px; flex: none; margin-top: 2px; color: var(--bad); }
  .cr-err .acts { margin-left: auto; display: flex; gap: 6px; flex: none; }
  .cr-note { padding: 12px 16px; border-radius: 12px; background: var(--sub); font-size: 13.5px; color: var(--muted); line-height: 1.5; }
  .cr-note b { color: var(--fg); }
  .merge-msg { display: grid; gap: 10px; padding: 16px 20px; border-top: 1px solid var(--line); }
  .merge-msg .ta { min-height: 90px; font-size: 13.5px; }
  .merge-row .spin { animation: cr-spin 1.2s linear infinite; }
  @keyframes cr-spin { to { transform: rotate(360deg); } }
  .merge-acts .gap { margin-left: auto; }
  .merge-acts .mi small { display: block; font-size: 12px; color: var(--muted); font-weight: 400; }
  .merge-acts .mi[aria-current="true"] { box-shadow: inset 0 0 0 1.5px var(--fg); }
  .merge-done { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 16px 20px; }
  .merge-done svg { width: 18px; height: 18px; }
  .merge-done b { font-size: 14.5px; }
  .merge-done .why { font-size: 13px; color: var(--muted); }
  .merge-done .r { margin-left: auto; display: flex; gap: 8px; }
  .rev-list { display: grid; gap: 6px; font-size: 13px; }
  .rev-list a, .rev-list span.cur { display: flex; align-items: center; gap: 8px; padding: 4px 8px; margin: 0 -8px; border-radius: 8px; }
  .rev-list a:hover { background: var(--tint); }
  .rev-list .cur { font-weight: 600; box-shadow: inset 0 0 0 1px var(--line); }
  .rev-list code { font: 500 12px var(--mono); color: var(--muted); }
  .rev-list small { margin-left: auto; color: var(--muted); font-size: 12px; }
  .files-scope { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .files-scope .sel { height: 32px; width: auto; min-width: 200px; font-size: 13px; }
  .diff-b td.n.cmtable { cursor: pointer; }
  .diff-b td.n.cmtable:hover { color: var(--fg); opacity: 1; text-decoration: underline; }
  .diff-note .thread-in { display: grid; gap: 10px; max-width: 820px; }
  .diff-note .cmt-h { height: 38px; }
  .diff-more td { text-align: center; padding: 10px !important; background: var(--sub); font-family: var(--font); }
  .inline-form { display: grid; gap: 8px; max-width: 820px; }
  .inline-form .ta { min-height: 80px; font-family: var(--font); font-size: 14px; }
  .inline-form .r { display: flex; gap: 8px; justify-content: flex-end; flex-wrap: wrap; }
  .pending-n { display: inline-grid; place-items: center; min-width: 18px; height: 18px; padding: 0 5px; margin-left: 6px; border-radius: 999px; background: var(--accent); color: var(--on-fill); font: 600 11px var(--font); }
  .rv-form { display: grid; gap: 12px; }
  .rv-form .opt { display: grid; grid-template-columns: 18px minmax(0, 1fr); gap: 10px; align-items: start; padding: 10px 12px; border-radius: 12px; box-shadow: inset 0 0 0 1px var(--line); cursor: pointer; font-size: 14px; }
  .rv-form .opt:has(input:checked) { box-shadow: inset 0 0 0 1.5px var(--fg); }
  .rv-form .opt input { accent-color: var(--fg); margin-top: 3px; }
  .rv-form .opt small { display: block; color: var(--muted); font-size: 12.5px; }
  .rv-form .opt[aria-disabled="true"] { opacity: .5; cursor: not-allowed; }
  .cf-files { display: grid; gap: 16px; }
  .cf-file { border-radius: 16px; box-shadow: inset 0 0 0 1px var(--line); background: var(--surface); overflow: hidden; }
  .cf-file.done { box-shadow: inset 0 0 0 1.5px var(--accent-text); }
  .cf-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; min-height: 46px; padding: 6px 12px 6px 16px; border-bottom: 1px solid var(--line); background: var(--sub); font-size: 13.5px; }
  .cf-head .fn { font: 600 13px var(--mono); overflow-wrap: anywhere; }
  .cf-head .r { margin-left: auto; display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .cf-head .st { font-size: 12.5px; color: var(--muted); }
  .cf-head .st.ok { color: var(--accent-text); font-weight: 600; } .cf-head .st.bad { color: var(--bad); font-weight: 600; }
  .cf-hunk { border-bottom: 1px solid var(--line); }
  .cf-hunk:last-child { border-bottom: 0; }
  .cf-hunk-h { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 8px 16px; font-size: 12.5px; color: var(--muted); background: var(--bg); }
  .cf-hunk-h .r { margin-left: auto; display: flex; gap: 6px; flex-wrap: wrap; }
  .cf-sides { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .cf-side { min-width: 0; border-left: 1px solid var(--line); }
  .cf-side:first-child { border-left: 0; }
  .cf-side h4 { padding: 6px 12px; font: 600 11.5px var(--font); color: var(--muted); text-transform: uppercase; letter-spacing: .04em; border-bottom: 1px solid var(--line); }
  .cf-side pre { margin: 0; padding: 6px 12px; font: 400 12.5px/1.7 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; min-height: 28px; }
  .cf-side.ours pre { background: var(--add-bg); } .cf-side.theirs pre { background: var(--del-bg); }
  .cf-editor { display: grid; gap: 8px; padding: 12px 16px 16px; }
  .cf-editor textarea { width: 100%; min-height: 220px; padding: 10px 12px; border: 0; border-radius: 12px; background: var(--bg); box-shadow: inset 0 0 0 1px var(--line); font: 400 12.5px/1.7 var(--mono); color: var(--fg); resize: vertical; tab-size: 4; white-space: pre; overflow-wrap: normal; overflow-x: auto; }
  .cf-editor textarea:focus { outline: none; box-shadow: inset 0 0 0 1.5px var(--fg); }
  .cf-editor .hint { font-size: 12.5px; color: var(--muted); }
  .cf-bar { position: sticky; bottom: 0; z-index: 5; display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin-top: 20px; padding: 14px 18px; border-radius: 16px; background: var(--surface); box-shadow: inset 0 0 0 1px var(--line), var(--shadow); }
  .cf-bar .inp { flex: 1; min-width: 220px; }
  .cf-bar .r { margin-left: auto; display: flex; gap: 8px; align-items: center; }
  .cf-seg { display: inline-flex; gap: 4px; }
  .cf-seg button[aria-pressed="true"] { box-shadow: inset 0 0 0 1.5px var(--fg); }
  @media (max-width: 900px) { .cf-sides { grid-template-columns: minmax(0, 1fr); } .cf-side { border-left: 0; border-top: 1px solid var(--line); } }
`;
export default css;
