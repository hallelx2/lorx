import { SEVERITY_WORD, type Severity } from "../format";

// The severity marks from the review design (OpenDesign project 83a10b67, lorx/site/review.html),
// as SVG symbols rendered once per page: an icon and a word, so colour is never the only signal.
export function SevIcons() {
  return (
    <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden="true" focusable="false">
      <symbol id="sev-critical" viewBox="0 0 24 24">
        <path d="M8.3 3.5h7.4l5.3 5.3v7.4l-5.3 5.3H8.3L3 16.2V8.8Z" fill="currentColor" />
        <path d="M12 7.5v5.5M12 16.2v.3" stroke="var(--surface)" strokeWidth="2.2" strokeLinecap="round" fill="none" />
      </symbol>
      <symbol id="sev-high" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" fill="currentColor" />
        <path d="M12 7.5v5.5M12 16.2v.3" stroke="var(--surface)" strokeWidth="2.2" strokeLinecap="round" fill="none" />
      </symbol>
      <symbol id="sev-medium" viewBox="0 0 24 24">
        <path d="M12 3.8 21.5 20H2.5Z" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinejoin="round" />
        <path d="M12 9.5v4.5M12 16.8v.3" stroke="currentColor" strokeWidth="2" strokeLinecap="round" fill="none" />
      </symbol>
      <symbol id="sev-low" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" strokeWidth="1.8" />
        <path d="M8.5 12h7" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
      </symbol>
      <symbol id="sev-info" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" strokeWidth="1.8" />
        <path d="M12 11v5.5M12 7.8v.3" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
      </symbol>
    </svg>
  );
}

export function SevTag({ severity }: { severity: Severity }) {
  return (
    <span className={`rf-sev ${severity}`}>
      <svg aria-hidden="true">
        <use href={`#sev-${severity}`} />
      </svg>
      {SEVERITY_WORD[severity]}
    </span>
  );
}
