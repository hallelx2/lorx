// Wired to the API (see src/lib/data-source.ts), so no longer generated.
//
// The design's /workflows showed one made-up repository's workflows. Workflows are files in a
// repository, at /{owner}/{repo}/actions/workflows; /actions lists the repositories.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/actions");
}
