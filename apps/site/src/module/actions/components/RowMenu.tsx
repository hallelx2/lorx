import { Ico } from "@/module/app/components/Ico";
import { RowMenuActions } from "../client/RunActions";
import type { RunRow } from "./RunsTable";

/** A run row's "…" menu: cancel or re-run it, copy its link. */
export function RowMenu({ run, owner, repo, canRun }: RunRow & { canRun: boolean }) {
  if (!canRun) return null;
  const id = `rm-${owner}-${repo}-${run.number}`.replace(/[^\w-]/g, "_");
  return (
    <div className="dd">
      <button type="button" className="iconbtn" data-dd={id} aria-expanded="false" aria-label={`Actions for ${run.workflow} #${run.number}`}>
        <Ico n="dots" />
      </button>
      <div className="menu" id={id} hidden>
        <RowMenuActions owner={owner} repo={repo} run={run.number} status={run.status} />
      </div>
    </div>
  );
}
