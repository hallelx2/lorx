// The docs' article pages (HAL-1715). The design set has the docs home (docs.html) but no article
// page, so this is built from the site's own tokens and type (public/css/lorx.css): a sections
// sidebar, the article, and the page's contents, collapsing to one column on a phone.
const css = String.raw`
  .docs-shell { display: grid; grid-template-columns: 232px minmax(0, 1fr) 208px; gap: 48px; align-items: start; padding-top: 28px; padding-bottom: 96px; }
  .docs-side, .docs-toc { position: sticky; top: 96px; max-height: calc(100vh - 120px); overflow: auto; font-size: 14px; }
  .docs-side h2 { font-size: 12px; font-weight: 650; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); margin: 22px 0 8px; }
  .docs-side h2:first-child { margin-top: 0; }
  .docs-side a { display: block; padding: 6px 10px; border-radius: var(--r-sm); color: var(--fg); text-decoration: none; line-height: 1.35; }
  .docs-side a:hover { background: var(--tint); }
  .docs-side a[aria-current="page"] { background: var(--accent-soft); color: var(--accent-text); font-weight: 600; }
  .docs-toc b { display: block; font-size: 12px; font-weight: 650; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); margin-bottom: 8px; }
  .docs-toc a { display: block; padding: 4px 0; color: var(--muted); text-decoration: none; line-height: 1.35; }
  .docs-toc a:hover { color: var(--fg); }
  .docs-toc a.d3 { padding-left: 12px; }
  .docs-mnav { display: none; }

  .doc { min-width: 0; }
  .doc .crumbs { justify-content: flex-start; margin-bottom: 14px; }
  .doc > header h1 { font-size: clamp(30px, 4vw, 40px); line-height: 1.15; letter-spacing: -.02em; font-weight: 700; margin: 0; }
  .doc > header p { margin: 12px 0 0; color: var(--muted); font-size: 18px; line-height: 1.5; max-width: 62ch; }
  .doc > header .raw-link { display: inline-flex; gap: 6px; margin-top: 14px; font-size: 13px; color: var(--muted); }
  .doc > header .raw-link a { color: inherit; }

  .prose { margin-top: 32px; font-size: 16.5px; line-height: 1.7; color: var(--fg); max-width: 72ch; }
  .prose > * + * { margin-top: 18px; }
  .prose h2 { font-size: 24px; line-height: 1.25; letter-spacing: -.01em; font-weight: 680; margin-top: 44px; scroll-margin-top: 96px; }
  .prose h3 { font-size: 19px; line-height: 1.3; font-weight: 650; margin-top: 32px; scroll-margin-top: 96px; }
  .prose h4 { font-size: 16px; font-weight: 650; margin-top: 24px; scroll-margin-top: 96px; }
  .prose h2 .anchor, .prose h3 .anchor, .prose h4 .anchor { margin-left: -1.1em; padding-right: .3em; color: var(--muted); text-decoration: none; opacity: 0; }
  .prose h2:hover .anchor, .prose h3:hover .anchor, .prose h4:hover .anchor { opacity: 1; }
  .prose a { color: var(--accent-text); text-decoration: underline; text-underline-offset: 3px; }
  .prose ul, .prose ol { padding-left: 1.3em; }
  .prose li + li { margin-top: 6px; }
  .prose strong { font-weight: 650; }
  .prose :not(pre) > code { font-family: var(--mono); font-size: .88em; padding: .12em .38em; border-radius: 6px; background: var(--tint); border: 1px solid var(--border); overflow-wrap: anywhere; }
  .prose .doc-code { position: relative; }
  .prose pre { margin: 0; padding: 16px 18px; border-radius: var(--r-md); background: var(--tint); border: 1px solid var(--border); overflow-x: auto; font-family: var(--mono); font-size: 13.5px; line-height: 1.6; }
  .prose .doc-code .copy { position: absolute; top: 8px; right: 8px; opacity: 0; transition: opacity .15s; }
  .prose .doc-code:hover .copy, .prose .doc-code .copy:focus-visible { opacity: 1; }
  .prose table { width: 100%; border-collapse: collapse; font-size: 15px; display: block; overflow-x: auto; }
  .prose th, .prose td { text-align: left; vertical-align: top; padding: 10px 12px; border-bottom: 1px solid var(--border); }
  .prose th { font-weight: 650; color: var(--muted); font-size: 13px; text-transform: uppercase; letter-spacing: .04em; }
  .prose blockquote { margin-left: 0; padding: 4px 16px; border-left: 3px solid var(--accent); color: var(--muted); }
  .tk-k { font-weight: 650; } .tk-s { color: var(--accent-text); } .tk-c { color: var(--muted); font-style: italic; } .tk-n { color: var(--ink-2); } .tk-f { font-weight: 600; }

  .doc-pager { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; margin-top: 64px; max-width: 72ch; }
  .doc-pager a { display: block; padding: 16px 18px; border: 1px solid var(--border); border-radius: var(--r-md); text-decoration: none; color: var(--fg); background: var(--surface); }
  .doc-pager a:hover { border-color: var(--accent); }
  .doc-pager small { display: block; color: var(--muted); font-size: 13px; margin-bottom: 4px; }
  .doc-pager b { font-weight: 620; }
  .doc-pager .next { text-align: right; grid-column: 2; }

  @media (max-width: 1100px) {
    .docs-shell { grid-template-columns: 220px minmax(0, 1fr); }
    .docs-toc { display: none; }
  }
  @media (max-width: 800px) {
    .docs-shell { grid-template-columns: minmax(0, 1fr); gap: 0; padding-top: 16px; }
    .docs-side { display: none; }
    .docs-mnav { display: block; margin-bottom: 20px; border: 1px solid var(--border); border-radius: var(--r-md); background: var(--surface); }
    .docs-mnav summary { padding: 12px 16px; cursor: pointer; font-weight: 600; font-size: 15px; }
    .docs-mnav .docs-side { display: block; position: static; max-height: none; padding: 0 12px 12px; }
    .prose { font-size: 16px; }
    .doc-pager { grid-template-columns: 1fr; }
    .doc-pager .next { grid-column: 1; }
  }
`;
export default css;
