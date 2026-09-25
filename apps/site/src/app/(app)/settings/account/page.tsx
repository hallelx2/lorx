// Hand-written: Settings → Account is live on lorx-server (src/lib/data-source.ts), so this route
// loads its data on the server. scripts/convert.mjs leaves a route file without its GENERATED
// banner alone.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { usesApi } from "@/lib/data-source";
import { SettingsAccountView } from "@/module/app/views/SettingsAccountView";
import { AccountSettingsView, accountSettingsMeta } from "@/module/app/views/AccountSettingsView";
import { gitHttpsOrigin, loadAccountSettings } from "@/module/app/server/account";

export const metadata: Metadata = accountSettingsMeta;

export default async function Page() {
  const me = await requireSession("/settings/account");
  if (!usesApi("settings-account")) return <SettingsAccountView />;
  const data = await loadAccountSettings(me.username);
  return <AccountSettingsView me={me} data={data} gitHttps={gitHttpsOrigin()} />;
}
