"use client";

import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { Icon } from "@/module/app/components/Icon";

type Props = { owner: string; repo: string; defaultBranch: string; https: string; ssh?: string | null };

/**
 * The design's empty-repository screen (repo-new.html): the clone URL by protocol, the commands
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
    <div className="term2">
      {text.split("\n").map((l, i) => (
        <span key={i}>
          <span className="p">$ </span>
          {l}
          {"\n"}
        </span>
      ))}
      <button className="icon-btn sm" data-copy={text} data-copy-msg="Commands copied." aria-label="Copy commands">
        <Icon id="d-copy" />
      </button>
    </div>
  );

  return (
    <>
      <section className="hero" data-od-id="empty-hero">
        <h1>This repository is empty</h1>
        <p>Push from any git client. Lorx is plain git, so nothing on your machine has to change.</p>
        <div className="urlrow">
          <div className="seg2" role="tablist" aria-label="Protocol">
            <button role="tab" aria-selected={proto === "https"} onClick={() => setProto("https")}>
              HTTPS
            </button>
            {ssh ? (
              <button role="tab" aria-selected={proto === "ssh"} onClick={() => setProto("ssh")}>
                SSH
              </button>
            ) : null}
          </div>
          <input className="inp mono" readOnly value={url} aria-label="Repository URL" id="empty-url" />
          <button className="btn btn-ghost btn-s" data-copy-from="#empty-url">
            <Icon id="d-copy" />
            Copy
          </button>
        </div>
        <div className={`waiting${landed ? " ok" : ""}`} role="status">
          <Icon id={landed ? "d-okc" : "d-run"} />
          <span>{landed ? "Your push landed. Loading the code…" : "Waiting for your first push. This page updates on its own."}</span>
        </div>
      </section>
      <div className="paths" data-od-id="setup-paths">
        <section className="path">
          <span className="ic">
            <Icon id="i-terminal" />
          </span>
          <h2>Start on your machine</h2>
          <p>A new project. Anything bit doesn&apos;t know goes straight to git, so these are the usual commands.</p>
          {term(fresh)}
        </section>
        <section className="path">
          <span className="ic">
            <Icon id="i-branch" />
          </span>
          <h2>Push an existing repository</h2>
          <p>Everything, with every branch and tag. Works with plain git.</p>
          {term(existing)}
        </section>
        <section className="path">
          <span className="ic">
            <Icon id="i-code" />
          </span>
          <h2>With plain git</h2>
          <p>No bit installed? A new project, from scratch, with git alone.</p>
          {term(plain)}
        </section>
      </div>
    </>
  );
}
