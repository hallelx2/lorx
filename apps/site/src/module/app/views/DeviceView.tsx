// /device: approving `bit auth login` (behaviors/wired/device.ts draws the steps in the card).
import Link from "next/link";
import { AppPage } from "../components/AppPage";

export const deviceMeta = { title: "Sign in bit on a device · Lorx", description: "" };

export function DeviceView() {
  return (
    <AppPage page="device" className="grid-bg dev-page">
      <section className="dev panel raised" data-card="" data-od-id="device-flow" />
      <p className="dev-foot">
        Didn&apos;t start this? Close the tab. Nothing happens until you approve. <Link href="/settings/account#security">See recent activity</Link>
      </p>
    </AppPage>
  );
}
