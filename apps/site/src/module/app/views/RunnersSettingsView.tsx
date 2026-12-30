// Runners for the signed-in account: they take jobs from every repository it owns.
import { StepUpDialog } from "@/module/cr/client/StepUpDialog";
import { AppPage, PageHead } from "../components/AppPage";
import { RunnersPanel, type Loaded, type Runner } from "../components/runners/RunnersPanel";

export const runnersSettingsMeta = { title: "Runners · Lorx", description: "" };

export function RunnersSettingsView({ runners }: { runners: Loaded<Runner[]> }) {
  return (
    <AppPage page="runners">
      <PageHead title="Runners" sub="Any machine with bit can take jobs, for every repository you own." />
      <RunnersPanel scope={{ kind: "account" }} runners={runners} manage now={Date.now()} />
      <StepUpDialog />
    </AppPage>
  );
}
