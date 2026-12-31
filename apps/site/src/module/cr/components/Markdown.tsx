// Descriptions, comments and reviews are Markdown (GitHub's flavour: tables, task lists,
// strikethrough, autolinks). Rendered to React elements, never to raw HTML: HTML in the text is
// shown as text, and link targets pass react-markdown's URL filter (no javascript: and the like).
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Ico, type Glyph } from "@/module/app/components/Ico";

type Node = { type: string; tagName?: string; value?: string; properties?: Record<string, unknown>; children?: Node[] };
const ALERTS: Record<string, [cls: string, title: string, icon: Glyph]> = {
  NOTE: ["note", "Note", "chat"],
  TIP: ["tip", "Tip", "bolt"],
  IMPORTANT: ["important", "Important", "shield"],
  WARNING: ["warn", "Warning", "warn"],
  CAUTION: ["caution", "Caution", "warn"],
};

/** GitHub's alerts (`> [!NOTE]`): marks the quote with its kind and drops the marker line. */
function rehypeAlerts() {
  const walk = (n: Node) => {
    n.children?.forEach(walk);
    if (n.tagName !== "blockquote") return;
    const text = n.children?.find((c) => c.tagName === "p")?.children?.[0];
    const m = text?.type === "text" ? /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][^\S\n]*(?:\n|$)/i.exec(text.value ?? "") : null;
    if (!m) return;
    text!.value = text!.value!.slice(m[0].length);
    n.properties = { ...n.properties, dataAlert: m[1].toUpperCase() };
  };
  return walk;
}

export function Markdown({ text, empty = "No description provided." }: { text: string; empty?: string }) {
  if (!text.trim()) return <p className="muted">{empty}</p>;
  return (
    <ReactMarkdown
      remarkPlugins={[remarkGfm]}
      rehypePlugins={[rehypeAlerts]}
      skipHtml
      components={{
        blockquote: ({ node, children }) => {
          const alert = ALERTS[String(node?.properties?.dataAlert)];
          if (!alert) return <blockquote>{children}</blockquote>;
          const [cls, title, icon] = alert;
          return (
            <div className={`co co-${cls}`}>
              <span className="co-i">
                <Ico n={icon} />
              </span>
              <div>
                <p className="co-t">{title}</p>
                {children}
              </div>
            </div>
          );
        },
        a: ({ href, children }) => (
          <a href={href} style={{ textDecoration: "underline", textUnderlineOffset: "3px" }} rel="nofollow noopener noreferrer" target={href?.startsWith("/") || href?.startsWith("#") ? undefined : "_blank"}>
            {children}
          </a>
        ),
      }}
    >
      {text}
    </ReactMarkdown>
  );
}
