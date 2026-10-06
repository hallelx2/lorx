// The Actions pages: the design's actions and run styles, plus what the live pages add (a
// scrolling log body, notices, workflow files and the per-repository summary).
import actionsCss from "@/module/app/styles/actions";
import runCss from "@/module/app/styles/run";

const extra = String.raw`
  .log-body { max-height: min(72vh, 900px); overflow: auto; }
  .log-note { padding: 12px 18px; }
  .log-pulse { display: inline-block; width: 7px; height: 7px; margin-right: 8px; border-radius: 50%; background: oklch(0.8 0.13 158); vertical-align: middle; animation: lx-pulse 1.2s ease-in-out infinite; }
  @keyframes lx-pulse { 50% { opacity: .25; } }
  @media (prefers-reduced-motion: reduce) { .log-pulse { animation: none; } }
  .act-wrap { display: inline-flex; flex-direction: column; align-items: flex-end; gap: 6px; }
  .act-err { color: var(--bad); font-size: 12.5px; max-width: 360px; text-align: right; }
  .acts .act-err { flex-basis: 100%; }
  .notice { display: flex; gap: 12px; align-items: flex-start; padding: 14px 18px; margin: 0 0 18px; border-radius: 14px; background: var(--sub); font-size: 14px; line-height: 1.55; }
  .notice > svg { width: 18px; height: 18px; flex: none; margin-top: 2px; color: var(--muted); }
  .notice.warn > svg { color: var(--bad); }
  .notice b { font-weight: 600; }
  .notice a { text-decoration: underline; text-underline-offset: 3px; }
  .problems { margin: 0 0 20px; }
  .problems .prow { display: grid; grid-template-columns: 18px minmax(0, 1fr); gap: 10px; padding: 12px 18px; border-top: 1px solid var(--line); font-size: 14px; }
  .problems .prow:first-of-type { border-top: 0; }
  .problems .prow svg { width: 16px; height: 16px; color: var(--bad); margin-top: 2px; }
  .problems .prow.warn svg { color: var(--muted); }
  .problems code { font-size: 12.5px; color: var(--muted); }
  .pager { display: flex; justify-content: center; padding: 18px 0 4px; }
  .wf { margin-bottom: 18px; }
  .wf-h { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; padding: 16px 20px; border-bottom: 1px solid var(--line); }
  .wf-h h2 { font-size: 16px; font-weight: 650; }
  .wf-h code { font-size: 12.5px; color: var(--muted); }
  .wf-h .last { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; color: var(--muted); }
  .wf-h .last svg { width: 15px; height: 15px; }
  .wf-h .last svg.ok { color: var(--accent-text); } .wf-h .last svg.bad { color: var(--bad); }
  .wf-h .r { margin-left: auto; display: flex; gap: 8px; align-items: flex-start; }
  .wf-src { margin: 0; padding: 12px 0; overflow-x: auto; font: 400 12.5px/1.7 var(--mono); max-height: 420px; overflow-y: auto; }
  .wf-src .ln { display: grid; grid-template-columns: 52px minmax(0, 1fr); white-space: pre; }
  .wf-src .ln .n { padding-right: 16px; text-align: right; color: var(--muted); opacity: .6; user-select: none; }
  .repo-runs .rrow { grid-template-columns: 20px minmax(0, 1fr) 150px 110px; }
  @media (max-width: 980px) { .repo-runs .rrow { grid-template-columns: 20px minmax(0, 1fr); } }
  .seg2 a { height: 30px; padding: 0 12px; border-radius: 999px; font-size: 13px; color: var(--muted); display: inline-flex; align-items: center; gap: 6px; }
  .seg2 a:hover { color: var(--fg); }
  a.job { color: inherit; }
  /* A day with nothing to measure: a faint dotted baseline, not a bar (a zero is a solid sliver). */
  .spark i.none { background: transparent; border-bottom: 2px dotted var(--line); border-radius: 0; }
  .spark i.hi.none { border-bottom-color: var(--muted); }
  .rrow .t .sub a { font-size: inherit; font-weight: inherit; color: inherit; }
  .rrow .t .sub a:hover { color: var(--fg); }
  .no-runs { margin-top: 18px; padding: 0; }
  /* A run with a review job has a sixth summary cell, Review (HAL-2270). */
  .summary.six { grid-template-columns: repeat(6, minmax(0, 1fr)); }
  @media (max-width: 980px) { .summary.six { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  .no-runs > summary { cursor: pointer; padding: 14px 20px; font-size: 14px; color: var(--muted); list-style: none; }
  .no-runs > summary::-webkit-details-marker { display: none; }
  .no-runs > summary::before { content: "▸"; display: inline-block; width: 16px; transition: transform .15s; }
  .no-runs[open] > summary::before { transform: rotate(90deg); }
  .no-runs > p { padding: 0 20px 10px; font-size: 13.5px; }
  .no-runs ul { display: flex; flex-wrap: wrap; gap: 6px 16px; padding: 4px 20px 18px; margin: 0; list-style: none; font-size: 13.5px; }
  .no-runs li a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .toolbar .seg2 { max-width: 100%; overflow-x: auto; scrollbar-width: none; }
  .toolbar .seg2::-webkit-scrollbar { display: none; }
  .toolbar .seg2 a { flex: none; }
  .rtitle .acts { flex-wrap: wrap; justify-content: flex-end; }
  @media (max-width: 520px) { .rtitle .acts { margin-left: 0; width: 100%; justify-content: flex-start; } .ph .acts { flex-wrap: wrap; } }
`;

export default actionsCss + runCss + extra;
