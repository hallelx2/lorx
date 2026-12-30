import type { Metadata } from "next";
import Link from "next/link";
import { PublicBehaviors } from "@/module/public/components/PublicBehaviors";

export const metadata: Metadata = {
  title: "Changelog · Lorx",
  description: "Releases of Lorx and the bit command line.",
};

const ENTRIES: { when: string; title: string; items: string[] }[] = [
  {
    when: "Current tree",
    title: "bit 0.1.7",
    items: [
      "Current bit version in crates/bit/Cargo.toml. The command reference is generated from bit --help.",
      "No bit-v0.1.7 tag is in this repository yet.",
    ],
  },
  {
    when: "6 Oct 2026",
    title: "bit 0.1.6",
    items: [
      "Tagged bit-v0.1.6. Runner slots, and review as a CI job against the run's base commit.",
      "Jobs of the same level can run concurrently. The step cache is kept across commits.",
    ],
  },
  {
    when: "28 Sep 2026",
    title: "bit 0.1.5",
    items: ["Tagged bit-v0.1.5. Cloud runners."],
  },
  {
    when: "27 Sep 2026",
    title: "bit 0.1.4",
    items: ["Tagged bit-v0.1.4. OpenAPI operation IDs."],
  },
  {
    when: "27 Sep 2026",
    title: "bit 0.1.3",
    items: ["Tagged bit-v0.1.3."],
  },
  {
    when: "After bit 0.1.6",
    title: "Forge, MCP and the GitHub CI bridge",
    items: [
      "Hosted Streamable HTTP MCP endpoint at /mcp.",
      "Linked GitHub repositories can report Lorx CI as a GitHub check.",
      "One-step runner install, background service, and machine labels.",
      "bit runs for remote CI. Lorx is licensed AGPL-3.0-only.",
    ],
  },
];

export default function Page() {
  return (
    <>
      <main id="main">
        <section className="page-hero">
          <div className="wrap">
            <p className="crumb">Changelog</p>
            <h1>
              What&apos;s <em>new</em> in Lorx.
            </h1>
            <p className="dek">Releases of Lorx and the bit command line, taken from git tags and the commits after them.</p>
          </div>
        </section>
        <section className="sec tight">
          <div className="wrap">
            <div className="timeline">
              {ENTRIES.map((e) => (
                <article key={e.title}>
                  <p className="when">{e.when}</p>
                  <h3>{e.title}</h3>
                  <ul>
                    {e.items.map((item) => (
                      <li key={item}>{item}</li>
                    ))}
                  </ul>
                </article>
              ))}
              <article>
                <p className="when">30 Dec 2026</p>
                <h3>Benchmark results</h3>
                <ul>
                  <li>
                    Lorx had the lowest median in 20 of 24 tests against act, Forgejo Actions and GitLab Runner.{" "}
                    <Link href="/benchmarks">See the results</Link>.
                  </li>
                </ul>
              </article>
            </div>
          </div>
        </section>
      </main>
      <PublicBehaviors />
    </>
  );
}
