// The design's flat /change-request showed one made-up request. Real ones live at
// /{owner}/{repo}/cr/{n}; the account's are listed at /change-requests.
import { redirect } from "next/navigation";

export default function Page() {
  redirect("/change-requests");
}
