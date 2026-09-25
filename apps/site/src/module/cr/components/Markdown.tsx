// Descriptions, comments and reviews are Markdown (GitHub's flavour: tables, task lists,
// strikethrough, autolinks). Rendered to React elements, never to raw HTML: HTML in the text is
// shown as text, and link targets pass react-markdown's URL filter (no javascript: and the like).
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

export function Markdown({ text, empty = "No description provided." }: { text: string; empty?: string }) {
  if (!text.trim()) return <p className="muted">{empty}</p>;
  return (
    <ReactMarkdown
      remarkPlugins={[remarkGfm]}
      skipHtml
      components={{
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
