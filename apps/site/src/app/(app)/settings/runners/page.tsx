// Hand-written: Settings → Runners is live on lorx-server (src/lib/data-source.ts): the account's
// runners, which take jobs from every repository it owns. scripts/convert.mjs leaves a route file
// without its GENERATED banner alone.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { usesApi } from "@/lib/data-source";
import { SettingsRunnersView } from "@/module/app/views/SettingsRunnersView";
import { RunnersSettingsView, runnersSettingsMeta } from "@/module/app/views/RunnersSettingsView";
import { loadAccountRunners } from "@/module/app/server/runners";

export const metadata: Metadata = runnersSettingsMeta;

export default async function Page() {
  await requireSession("/settings/runners");
  if (!usesApi("settings-runners")) return <SettingsRunnersView />;
  return <RunnersSettingsView runners={await loadAccountRunners()} />;
}
