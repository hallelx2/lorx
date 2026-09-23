import Link from "next/link";
import { BrandMark } from "./BrandMark";

const COLUMNS: [string, [string, string][]][] = [
  ["Product", [["Git hosting", "/product#hosting"], ["Actions engine", "/product#actions"], ["Review engine", "/product#review"], ["bit CLI", "/product#bit"], ["Lorx for Teams", "/product#teams"]]],
  ["Company", [["About us", "/about"], ["Careers", "/company#careers"], ["Press kit", "/company#press"], ["Contact", "/company#contact"]]],
  ["Resources", [["Docs", "/docs"], ["Guides", "/docs#guides"], ["Security", "/about#security"], ["Pricing", "/pricing"]]],
  ["Open source", [["Install bit", "/#bit"], ["Source code", "https://github.com/hallelx2/lorx"], ["Sign in", "/register#signin"], ["Create an account", "/register"]]],
];

/** Ported from the footer template in design-source/site/js/lorx.js. The newsletter form is wired by behaviors/site.ts. */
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
            <p>The code forge built on plain git — with an actions engine, an automatic review engine and bit, a Rust CLI.</p>
            <form className="newsletter" noValidate data-newsletter="">
              <label htmlFor="nl-email" className="sr-only">
                Email for product updates
              </label>
              <input id="nl-email" type="email" placeholder="Your email for product news" autoComplete="email" />
              <button className="btn btn-accent btn-sm" type="submit">
                Subscribe
              </button>
            </form>
            <p className="nl-msg" role="status"></p>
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
          <span>© 2026 Lorx · Apache-2.0</span>
          <div className="socials">
            <a href="https://github.com/hallelx2/lorx" aria-label="Lorx source on GitHub">
              <svg>
                <use href="#i-github" />
              </svg>
            </a>
            <a href="#" aria-label="Lorx on X">
              <svg>
                <use href="#i-x" />
              </svg>
            </a>
            <a href="#" aria-label="Lorx on LinkedIn">
              <svg>
                <use href="#i-in" />
              </svg>
            </a>
          </div>
        </div>
        <p className="foot-legal">Lorx is open source under the Apache-2.0 licence. git is a trademark of Software Freedom Conservancy; Lorx is not affiliated with it.</p>
      </div>
    </footer>
  );
}
