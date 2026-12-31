// Workflows are files in a repository, at /{owner}/{repo}/actions/workflows; /actions lists the
// account's runs.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/actions");
}
