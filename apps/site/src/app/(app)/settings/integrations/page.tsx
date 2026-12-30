// /settings/integrations: linked GitHub repositories and the MCP address agents use.
import type { Metadata } from "next";
import { requireSession } from "@/lib/session.server";
import { gitHttpsOrigin } from "@/module/app/server/account";
import { loadIntegrations } from "@/module/app/server/integrations";
import { integrationsMeta, IntegrationsView } from "@/module/app/views/IntegrationsView";

export const metadata: Metadata = integrationsMeta;

export default async function Page() {
  const me = await requireSession("/settings/integrations");
  return <IntegrationsView data={await loadIntegrations(me.username)} mcpUrl={`${gitHttpsOrigin()}/mcp`} now={Date.now()} />;
}
