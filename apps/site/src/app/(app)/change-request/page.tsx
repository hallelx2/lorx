// Wired to the API (see src/lib/data-source.ts), so no longer generated: scripts/convert.mjs
// leaves a route file alone once it stops starting with its GENERATED banner.
//
// The design's flat /change-request is one made-up request. Real ones live at
// /{owner}/{repo}/cr/{n}; with no request named here, go to the dashboard.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/dashboard");
}
