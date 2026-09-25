import Link from "next/link";
import { Icon } from "@/module/app/components/Icon";
import { branchesPath, commitPath, commitsPath, comparePath, treePath } from "@/lib/paths";
import type { Ref, Repo } from "../data.server";
import { ago, stamp } from "../format";
import { CodePage } from "../components/CodePage";

type Props = { repo: Repo; kind: "branch" | "tag"; refs: Ref[]; q: string; branchCount: number; tagCount: number };

export function BranchesView({ repo, kind, refs, q, branchCount, tagCount }: Props) {
  const o = repo.owner.username;
  const base = branchesPath(o, repo.name);
  const sorted = [...refs].sort((a, b) => Number(b.default) - Number(a.default) || (b.committed_at ?? "").localeCompare(a.committed_at ?? ""));
  return (
    <CodePage repo={repo}>
      <div className="ph">
        <div>
          <h1>{kind === "branch" ? "Branches" : "Tags"}</h1>
          <p>{kind === "branch" ? "Every branch, the default first, then the most recently committed to." : "Every tag, newest first."}</p>
        </div>
      </div>
      <nav className="utabs" aria-label="Refs">
        <Link href={base} aria-current={kind === "branch" ? "page" : undefined}>
          <Icon id="i-branch" />
          Branches <span className="n">{branchCount}</span>
        </Link>
        <Link href={`${base}?kind=tag`} aria-current={kind === "tag" ? "page" : undefined}>
          <Icon id="d-tag" />
          Tags <span className="n">{tagCount}</span>
        </Link>
      </nav>
      <form className="bfilter" method="get" action={base} role="search">
        {kind === "tag" ? <input type="hidden" name="kind" value="tag" /> : null}
        <div className="search">
          <Icon id="i-search" />
          <input name="q" defaultValue={q} placeholder={kind === "branch" ? "Find a branch" : "Find a tag"} aria-label={kind === "branch" ? "Find a branch" : "Find a tag"} />
        </div>
        {q ? (
          <Link className="btn btn-ghost btn-s" href={kind === "tag" ? `${base}?kind=tag` : base}>
            Clear
          </Link>
        ) : null}
      </form>
      <section className="box rows">
        {sorted.map((r) => (
          <div className="brow" key={r.name}>
            <Icon id={kind === "branch" ? "i-branch" : "d-tag"} />
            <div>
              <div className="n">
                <Link href={treePath(o, repo.name, r.name)}>{r.name}</Link>
                {r.default ? <span className="lb solid">Default</span> : null}
                {r.protected ? (
                  <span className="lb" title="A branch rule applies to it">
                    <Icon id="d-shield" />
                    Protected
                  </span>
                ) : null}
                {r.signature ? (
                  <span className="vbadge" style={r.signature.verified ? undefined : { color: "var(--muted)" }}>
                    {r.signature.verified ? "Verified tag" : "Unverified tag"}
                  </span>
                ) : null}
              </div>
              <small>
                {r.committed_at ? (
                  <>
                    Updated{" "}
                    <time dateTime={r.committed_at} title={stamp(r.committed_at)}>
                      {ago(r.committed_at)}
                    </time>{" "}
                    ·{" "}
                  </>
                ) : null}
                <Link href={commitPath(o, repo.name, r.sha)}>
                  <code>{r.sha.slice(0, 7)}</code>
                </Link>
              </small>
            </div>
            <div className="r">
              <Link className="btn btn-ghost btn-xs" href={commitsPath(o, repo.name, r.name)}>
                <Icon id="d-history" />
                History
              </Link>
              {kind === "branch" && !r.default ? (
                <Link className="btn btn-ghost btn-xs" href={comparePath(o, repo.name, repo.default_branch, r.name)}>
                  <Icon id="i-cr" />
                  Compare
                </Link>
              ) : null}
            </div>
          </div>
        ))}
        {!sorted.length ? (
          <div className="code-empty">
            <b>{q ? "Nothing matches" : kind === "branch" ? "No branches yet" : "No tags yet"}</b>
            {q ? `No ${kind === "branch" ? "branch" : "tag"} name contains “${q}”.` : kind === "branch" ? "Push one and it shows up here." : "Push a tag with git push --tags."}
          </div>
        ) : null}
      </section>
    </CodePage>
  );
}

