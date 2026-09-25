// /profile (the design's page) is your own account page, which lives at /{username}.
import { redirect } from "next/navigation";
import { requireSession } from "@/lib/session.server";
import { profilePath } from "@/lib/paths";

export default async function Page() {
  const me = await requireSession("/profile");
  redirect(profilePath(me.username));
}
