// /repo-new (the design's page name) is /new.
import { redirect } from "next/navigation";
import { newRepoPath } from "@/lib/paths";

export default function Page() {
  redirect(newRepoPath());
}
