// /settings/runners: the account's runners, which take jobs from every repository it owns.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { RunnersSettingsView, runnersSettingsMeta } from "@/module/app/views/RunnersSettingsView";
import { loadAccountRunners } from "@/module/app/server/runners";

export const metadata: Metadata = runnersSettingsMeta;

export default async function Page() {
  await requireSession("/settings/runners");
  return <RunnersSettingsView runners={await loadAccountRunners()} />;
}
