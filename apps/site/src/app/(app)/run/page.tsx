// Wired to the API (see src/lib/data-source.ts), so no longer generated.
//
// The design's /run showed one made-up run. Real runs live at /{owner}/{repo}/actions/runs/{n};
// /actions lists the latest run of each repository, so the flat route goes there.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/actions");
}
