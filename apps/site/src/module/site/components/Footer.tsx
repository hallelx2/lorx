import Link from "next/link";
import { BrandMark } from "./BrandMark";

const COLUMNS: [string, [string, string][]][] = [
  ["Product", [["Fast CI", "/product#actions"], ["Git hosting", "/product#hosting"], ["Change requests", "/product#requests"], ["bit", "/product#bit"], ["Move from GitHub", "/product#move"]]],
  ["Company", [["About", "/about"], ["Press kit", "/company#press"], ["Contact", "/company#contact"]]],
  ["Resources", [["Docs", "/docs"], ["Guides", "/docs#guides"], ["Security", "/about#security"], ["Pricing", "/pricing"]]],
  ["Get started", [["Install bit", "/#bit"], ["Sign in", "/register#signin"], ["Create an account", "/register"]]],
];

/** Ported from the footer template in design-source/site/js/lorx.js. */
export function Footer() {
  return (
    <footer className="footer" data-od-id="footer">
      <div className="container">
        <div className="foot-top">
          <div className="foot-about">
            <Link href="/" className="brand">
              <BrandMark />
              Lorx
            </Link>
            <p>Fast CI that only runs what changed, with your code and reviews right next to it. Free to start.</p>
            <Link href="/register" className="btn btn-accent btn-sm" style={{ marginTop: "24px" }}>
              Get started free
            </Link>
          </div>
          {COLUMNS.map(([title, items]) => (
            <div className="foot-col" key={title}>
              <h4>{title}</h4>
              <ul>
                {items.map(([label, href]) => (
                  <li key={label}>{href.startsWith("http") ? <a href={href}>{label}</a> : <Link href={href}>{label}</Link>}</li>
                ))}
              </ul>
            </div>
          ))}
        </div>
        <div className="foot-bottom">
          <span>© 2026 Lorx</span>
        </div>
        <p className="foot-legal">git is a trademark of Software Freedom Conservancy; Lorx is not affiliated with it.</p>
      </div>
    </footer>
  );
}
