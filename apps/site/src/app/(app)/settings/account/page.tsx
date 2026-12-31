// /settings/account: tokens, SSH keys, sign-in methods, the security log and the account itself.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { AccountSettingsView, accountSettingsMeta } from "@/module/app/views/AccountSettingsView";
import { gitHttpsOrigin, loadAccountSettings } from "@/module/app/server/account";

export const metadata: Metadata = accountSettingsMeta;

export default async function Page() {
  const me = await requireSession("/settings/account");
  const data = await loadAccountSettings(me.username);
  return <AccountSettingsView me={me} data={data} gitHttps={gitHttpsOrigin()} />;
}
