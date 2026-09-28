// Settings → Runners for the signed-in account, live on lorx-server (src/app/(app)/settings/
// runners/page.tsx loads it). The runners here take jobs from every repository the account owns.
import Link from "next/link";
import css from "../styles/settings-runners";
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { RunnersPanel, type Loaded, type Runner } from "../components/runners/RunnersPanel";

export const runnersSettingsMeta = { title: "Runners · Your settings · Lorx", description: "" };

export function RunnersSettingsView({ runners }: { runners: Loaded<Runner[]> }) {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <div style={{ maxWidth: "960px" }}>
          <p className="muted" style={{ margin: "0 0 12px", fontSize: "13px" }}>
            <Link href="/settings/account">Your settings</Link> / Runners
          </p>
          <RunnersPanel scope={{ kind: "account" }} runners={runners} manage now={Date.now()} />
        </div>
      </main>
      <StepUpDialog />
      <AppPageBehaviors page="code" body={{ nav: "" }} />
    </>
  );
}
