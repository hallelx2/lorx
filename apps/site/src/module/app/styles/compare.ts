const css = String.raw`
  .refs { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 14px 16px;  background: var(--surface); box-shadow: inset 0 0 0 1px var(--line); }
  .refs > svg { width: 18px; height: 18px; color: var(--muted); }
  .refs .ref { display: inline-flex; align-items: center; gap: 8px; }
  .refs .ref span { font-size: 12.5px; color: var(--muted); }
  .refs .sel { width: auto; min-width: 190px; height: 36px; font: 500 13px var(--mono); }
  .refs .swap { margin: 0 2px; }
  .refs .status { margin-left: auto; display: inline-flex; align-items: center; gap: 8px; font-size: 13.5px; }
  .refs .status svg { width: 16px; height: 16px; }
  .refs .status.ok svg { color: var(--accent-text); } .refs .status.bad { color: var(--bad); }
  .cmp-grid { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 28px; align-items: start; margin-top: 22px; }
  .formbox { padding: 20px; display: grid; gap: 16px; }
  .formbox .inp.title { height: 46px; font-size: 16px; font-weight: 500; }
  .formbox .ta { min-height: 170px; }
  .formbox .ta-tabs { display: flex; gap: 14px; font-size: 13px; }
  .formbox .ta-tabs button { position: relative; height: 30px; color: var(--muted); }
  .formbox .ta-tabs [aria-selected="true"] { color: var(--fg); font-weight: 500; }
  .formbox .ta-tabs [aria-selected="true"]::after { content: ''; position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: var(--fg);  }
  .preview { min-height: 170px; padding: 12px 14px;  box-shadow: inset 0 0 0 1px var(--line); }
  .open-row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .open-row .r { margin-left: auto; display: flex; gap: 8px; }
  .pre { display: grid; gap: 0; }
  .pre-row { display: grid; grid-template-columns: 20px minmax(0, 1fr) auto; gap: 12px; align-items: start; padding: 12px 16px; border-top: 1px solid var(--line); font-size: 13.5px; }
  .pre-row:first-child { border-top: 0; }
  .pre-row > svg { width: 17px; height: 17px; margin-top: 1px; color: var(--muted); }
  .pre-row > svg.ok { color: var(--accent-text); } .pre-row > svg.bad { color: var(--bad); }
  .pre-row b { display: block; font-weight: 500; font-size: 14px; }
  .pre-row small { display: block; color: var(--muted); font-size: 12.5px; margin-top: 2px; }
  .side-pick { display: grid; gap: 6px; }
  .side-pick label { display: flex; align-items: center; gap: 10px; font-size: 14px; padding: 6px 8px; margin: 0 -8px;  cursor: pointer; }
  .side-pick label:hover { background: var(--tint); }
  .side-pick small { margin-left: auto; font-size: 12px; color: var(--muted); }
  .side-pick input { accent-color: var(--fg); width: 16px; height: 16px; }
  .crow svg { width: 16px; height: 16px; color: var(--muted); }
  .crow small { display: block; color: var(--muted); font-size: 12.5px; }
  .crow code { font-size: 12.5px; }
  .frow2 { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; gap: 12px; align-items: center; padding: 11px 20px; font-size: 13.5px; }
  .frow2 svg { width: 15px; height: 15px; color: var(--muted); }
  .frow2 span.p { font: 500 13px var(--mono); overflow-wrap: anywhere; }
  .frow2 .ch { font: 500 12.5px var(--mono); white-space: nowrap; }
  .stackrow { display: flex; align-items: flex-start; gap: 10px; }
  @media (max-width: 1100px) { .cmp-grid { grid-template-columns: minmax(0, 1fr); } .refs .status { margin-left: 0; } }
`;
export default css;
