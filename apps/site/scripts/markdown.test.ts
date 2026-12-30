// README rendering (src/module/code/markdown.server.ts): GitHub's alerts, task lists and tables in
// the design's classes, and nothing a README writes can run script, restyle the app or forge the
// page's own controls. `bun test scripts/markdown.test.ts`.
// @ts-expect-error bun:test is Bun's own module; the site does not install Bun's type declarations.
import { describe, expect, mock, test } from "bun:test";

mock.module("server-only", () => ({}));
const { renderMarkdown } = await import("@/module/code/markdown.server");
const ctx = { owner: "ann", repo: "app", ref: "main", path: "docs/README.md" };
const html = (md: string) => renderMarkdown(md, ctx).html;

describe("what a README can say", () => {
  test("each of GitHub's alerts becomes its callout", () => {
    for (const [kind, cls] of [["NOTE", "note"], ["TIP", "tip"], ["IMPORTANT", "important"], ["WARNING", "warn"], ["CAUTION", "caution"]]) {
      const out = html(`> [!${kind}]\n> Read **this**.\n>\n> - and this`);
      expect(out).toContain(`class="co co-${cls}"`);
      expect(out).toContain("<strong>this</strong>");
      expect(out).toContain("<li>and this</li>");
      expect(out).not.toContain("[!");
    }
  });
  test("a quote that is not an alert stays a quote", () => {
    expect(html("> [!SHOUT]\n> hi")).toContain("<blockquote>");
    expect(html("> plain")).toContain("<blockquote>");
  });
  test("task lists say their state in words; a mixed list is left as written", () => {
    const out = html("- [x] one\n- [ ] two");
    expect(out).toContain('<ul class="tasks">');
    expect(out).toMatch(/class="done"><i role="img" aria-label="Done"><\/i>/);
    expect(out).toMatch(/class="todo"><i role="img" aria-label="To do"><\/i>/);
    expect(html("- [x] one\n- two")).not.toContain('class="tasks"');
  });
  test("a code block copies exactly its text", () => {
    const code = `echo "a & b" < 'c' $& $1`;
    const out = html(`\`\`\`sh\n${code}\n\`\`\``);
    expect(out).toContain('data-copy="echo &quot;a &amp; b&quot; &lt; \'c\' $&amp; $1"');
    expect(out.match(/class="cl"/g)?.length).toBe(1);
  });
  test("the title and the lines under it open the page; the outline lists h2 and h3", () => {
    const r = renderMarkdown("# App\n\nWhat it is.\n\n## Use `it`\n\n### More\n\n## Use `it`\n", ctx);
    expect(r.html).toMatch(/^<div class="rd-hero"><h1 id="app">App<\/h1>\s*<p>What it is\.<\/p>\s*<\/div>/);
    expect(r.toc).toEqual([
      { id: "use-it", text: "Use it", depth: 2 },
      { id: "more", text: "More", depth: 3 },
      { id: "use-it-1", text: "Use it", depth: 2 },
    ]);
  });
  test("links and images resolve inside the repository", () => {
    expect(html("[a](../src/x.rs#L3)")).toContain('href="/ann/app/blob/main/src/x.rs#L3"');
    expect(html("![a](img/x.png)")).toContain("path=docs%2Fimg%2Fx.png");
    expect(html("[bad](%E0%A4%A)")).toContain("<a ");
  });
  test("a repository's own SVG shows its description, since the server never serves one as an image", () => {
    const out = html("[![build passing](img/b.svg)](https://ci.example)");
    expect(out).toContain("build passing");
    expect(out).not.toContain("<img");
    expect(html("![x](https://img.example/b.svg)")).toContain("<img");
  });
  test("an empty README renders nothing", () => expect(html("")).toBe(""));
});

describe("what a README cannot do", () => {
  test("no script, handler, style, frame, form or javascript: link", () => {
    const out = html(`<script>alert(1)</script><img src=x onerror=alert(1)><p style="position:fixed">x</p><iframe src="//e"></iframe><form><input type=password></form>\n\n[x](javascript:alert(1)) <svg onload=alert(1)>`);
    for (const bad of ["<script", "onerror", "onload", "style=", "<iframe", "<form", "password", "javascript:", "<svg"]) expect(out).not.toContain(bad);
  });
  test("it cannot use the app's classes or its data-* controls", () => {
    const out = html('<div class="modal btn co" data-copy="rm -rf /"><button data-dialog="x">go</button><p class="toast">t</p></div>');
    for (const bad of ["modal", "btn", "toast", "data-copy", "data-dialog", "<button"]) expect(out).not.toContain(bad);
  });
  test("it cannot forge the marks the page's own buttons are put in at", () => {
    const out = html("lorx-00000000-0000-0000-0000-000000000000:0;\n\n```sh\nls\n```");
    expect(out.match(/<button/g)?.length).toBe(1);
    expect(out).toContain("lorx-00000000-0000-0000-0000-000000000000:0;");
  });
  test("a language name is text", () => {
    expect(html('```"><img/src=x>\nls\n```')).not.toContain("<img");
  });
});
