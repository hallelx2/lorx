const css = String.raw`
  .tabpanel { padding-top: 24px; }
  .merge-acts { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 16px 20px; border-top: 1px solid var(--line); background: var(--sub); }
  .merge-acts .btn[disabled] { opacity: .45; cursor: not-allowed; }
  .merge-acts .why { font-size: 13px; color: var(--muted); }
  .merge-acts .why b { color: var(--bad); font-weight: 500; }
  .checks[hidden] { display: none; }
  .rv { display: grid; gap: 10px; }
  .rv div { display: flex; align-items: center; gap: 10px; font-size: 14px; }
  .rv .s { margin-left: auto; width: 16px; height: 16px; }
  .rv .s.ok { color: var(--accent-text); } .rv .s.bad { color: var(--bad); } .rv .s.wait { color: var(--muted); }
  .rv .bot { width: 20px; height: 20px;  display: grid; place-items: center; background: var(--tint-2); }
  .rv .bot svg { width: 12px; height: 12px; }
  .prov { display: grid; gap: 6px; font-size: 13px; color: var(--muted); }
  .prov b { color: var(--fg); font-weight: 500; }
  /* files */
  .ftl { display: grid; gap: 2px; }
  .ftl a { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; gap: 8px; align-items: center; height: 34px; padding: 0 10px;  font-size: 13px; }
  .ftl a:hover { background: var(--tint); }
  .ftl a svg { width: 15px; height: 15px; color: var(--muted); }
  .ftl a span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--mono); font-size: 12.5px; }
  .ftl a small { font: 500 11.5px var(--mono); color: var(--muted); }
  .ftl a.viewed span { color: var(--muted); }
  .files-bar { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin-bottom: 14px; font-size: 13.5px; color: var(--muted); }
  .files-bar .r { margin-left: auto; display: flex; gap: 8px; align-items: center; }
  .progress-v { display: inline-flex; align-items: center; gap: 8px; }
  .progress-v i { display: block; width: 90px; height: 6px;  background: var(--tint-2); overflow: hidden; }
  .progress-v i b { display: block; height: 100%; background: var(--fg); transition: width .3s; }
  .viewed-l { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--muted); cursor: pointer; }
  .viewed-l input { accent-color: var(--fg); }
  .diff-b tr.pair td { vertical-align: top; }
  .diff-b td.sd { background: var(--del-bg); } .diff-b td.sa { background: var(--add-bg); } .diff-b td.se { background: var(--sub); }
  .diff-b tr.pair td.n + td { width: 50%; white-space: pre-wrap; overflow-wrap: anywhere; }
  .diff-b tr.ctx td.n + td { white-space: pre-wrap; overflow-wrap: anywhere; }
`;
export default css;
