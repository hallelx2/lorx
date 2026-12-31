"use client";

import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { Ico, type Glyph } from "@/module/app/components/Ico";
import { St } from "@/module/app/components/State";

type Props = { owner: string; repo: string; defaultBranch: string; https: string; ssh?: string | null };

/**
 * A repository with nothing in it yet: the clone URL by protocol, the commands
 * to push, and "waiting for your first push", which is real: the repository is polled and the
 * page re-renders with the code as soon as something lands.
 */
export function EmptyRepo({ owner, repo, defaultBranch, https, ssh }: Props) {
  const router = useRouter();
  const [proto, setProto] = useState<"https" | "ssh">("https");
  const [landed, setLanded] = useState(false);
  const url = proto === "ssh" && ssh ? ssh : https;

  useEffect(() => {
    let stop = false;
    const tick = async () => {
      if (stop || document.hidden) return;
      const r = await api()
        .GET("/api/v1/repos/{owner}/{repo}", { params: { path: { owner, repo } } })
        .catch(() => null);
      if (!stop && r?.data && !r.data.empty) {
        stop = true;
        setLanded(true);
        router.refresh();
      }
    };
    const id = window.setInterval(tick, 5000);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
  }, [owner, repo, router]);

  const fresh = `bit init\nbit remote add origin ${url}\nbit push -u origin ${defaultBranch}`;
  const existing = `git remote add lorx ${url}\ngit push --mirror lorx`;
  const plain = `git init\ngit add .\ngit commit -m "first commit"\ngit branch -M ${defaultBranch}\ngit remote add origin ${url}\ngit push -u origin ${defaultBranch}`;
  const term = (text: string) => (
    <div className="cb">
      <div className="cb-top">
        <span className="cb-t">shell</span>
        <button type="button" className="cb-cp" data-copy={text} data-copy-msg="Commands copied." aria-label="Copy commands">
          <Ico n="copy" />
          Copy
        </button>
      </div>
      <pre className="cb-body">
        {text.split("\n").map((l, i) => (
          <span className="cl" key={i}>
            <span className="tk-c">$ </span>
            {l}
          </span>
        ))}
      </pre>
    </div>
  );
  const ways: [Glyph, string, string, string][] = [
    ["term", "Start on your machine", "A new project. Anything bit doesn't know goes straight to git, so these are the usual commands.", fresh],
    ["branch", "Push an existing repository", "Everything, with every branch and tag. Works with plain git.", existing],
    ["file", "With plain git", "No bit installed? A new project, from scratch, with git alone.", plain],
  ];

  return (
    <>
      <section className="panel raised empty-repo" data-od-id="empty-hero">
        <h2>This repository is empty</h2>
        <p>Push from any git client. Lorx is plain git, so nothing on your machine has to change.</p>
        <div className="urlrow">
          <span className="seg" role="tablist" aria-label="Protocol">
            <button type="button" role="tab" className={proto === "https" ? "on" : undefined} aria-selected={proto === "https"} onClick={() => setProto("https")}>
              HTTPS
            </button>
            {ssh ? (
              <button type="button" role="tab" className={proto === "ssh" ? "on" : undefined} aria-selected={proto === "ssh"} onClick={() => setProto("ssh")}>
                SSH
              </button>
            ) : null}
          </span>
          <div className="code">
            <span className="ell" id="empty-url">
              {url}
            </span>
            <button type="button" className="cp" data-copy={url} data-copy-msg="Clone address copied.">
              Copy
            </button>
          </div>
        </div>
        <p className="waiting" role="status">
          <St kind={landed ? "passed" : "running"} label={landed ? "Landed" : "Waiting"} />
          {landed ? "Your push landed. Loading the code…" : "Waiting for your first push. This page updates on its own."}
        </p>
      </section>
      <div className="ways" data-od-id="setup-paths">
        {ways.map(([icon, title, why, commands]) => (
          <section className="panel" key={title}>
            <div className="panel-h">
              <Ico n={icon} />
              <h2>{title}</h2>
            </div>
            <div className="way">
              <p>{why}</p>
              {term(commands)}
            </div>
          </section>
        ))}
      </div>
    </>
  );
}
