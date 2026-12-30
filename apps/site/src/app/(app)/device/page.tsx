// /device?code=: approve a device that is signing in with bit.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { DeviceView, deviceMeta } from "@/module/app/views/DeviceView";

export const metadata: Metadata = deviceMeta;

export default async function Page() {
  await requireSession("/device");
  return <DeviceView />;
}
