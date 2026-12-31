"use client";
// How to connect an MCP client to this server, for the client you use. The token is yours to
// paste: this page never shows one.
import { useState } from "react";
import { Ico } from "./Ico";

const CLIENTS = ["Cursor", "Claude", "Other"] as const;

function setup(client: (typeof CLIENTS)[number], url: string): [title: string, text: string] {
  const auth = "Bearer lorx_pat_…";
  if (client === "Cursor") return ["~/.cursor/mcp.json", JSON.stringify({ mcpServers: { lorx: { url, headers: { Authorization: auth } } } }, null, 2)];
  if (client === "Claude") return ["shell", `claude mcp add --transport http lorx ${url} \\\n  --header "Authorization: ${auth}"`];
  return ["request", `POST ${url}\nAuthorization: ${auth}\nContent-Type: application/json`];
}

export function McpSetup({ url, tools }: { url: string; tools: readonly string[] }) {
  const [client, setClient] = useState<(typeof CLIENTS)[number]>("Cursor");
  const [title, text] = setup(client, url);
  return (
    <>
      <div className="mcp-h">
        <p className="eyebrow">Tools agents get · {tools.length}</p>
        <span className="seg" role="group" aria-label="MCP client">
          {CLIENTS.map((c) => (
            <button key={c} type="button" className={c === client ? "on" : undefined} aria-pressed={c === client} onClick={() => setClient(c)}>
              {c}
            </button>
          ))}
        </span>
      </div>
      <div className="tchips">
        {tools.map((t) => (
          <span className="tchip" key={t}>
            {t}
          </span>
        ))}
      </div>
      <div className="cb" style={{ marginTop: 14 }}>
        <div className="cb-top">
          <span className="cb-t">{title}</span>
          <button type="button" className="cb-cp" data-copy={text} data-copy-msg="Copied. Put your own token in.">
            <Ico n="copy" />
            Copy
          </button>
        </div>
        <pre className="cb-body" style={{ padding: "12px 16px" }}>
          {text}
        </pre>
      </div>
    </>
  );
}
