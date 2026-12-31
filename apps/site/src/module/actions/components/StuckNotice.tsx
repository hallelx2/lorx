import { Ico } from "@/module/app/components/Ico";

/** Runs waiting over two minutes: no runner with the labels their jobs ask for has taken them. */
export function StuckNotice({ count, children }: { count: number; children: React.ReactNode }) {
  if (!count) return null;
  return (
    <div className="note" role="status" style={{ marginBottom: 14 }}>
      <Ico n="clock" />
      <div>
        <b>{count === 1 ? "1 run is" : `${count} runs are`} waiting for a runner.</b> No runner with the labels these jobs ask for has taken them. {children}
      </div>
    </div>
  );
}
