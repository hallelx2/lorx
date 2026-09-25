// Wired to the API (see src/lib/data-source.ts), so no longer generated: scripts/convert.mjs
// leaves a route file alone once it stops starting with its GENERATED banner.
//
// The design's flat /change-requests lists change requests across the viewer's repositories.
// The API has no endpoint for that yet (only GET /repos/{owner}/{repo}/crs, per repository), so
// this sends the visitor to the dashboard, which lists their repositories, rather than showing
// the design's made-up list. Each repository's list is /{owner}/{repo}/crs.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/dashboard");
}
