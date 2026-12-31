// The design's flat /run showed one made-up run. Real runs live at /{owner}/{repo}/actions/runs/{n};
// /actions lists the account's latest.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/actions");
}
