// Calls a running Lorx server through this app's real API client.
//   LORX_API=http://127.0.0.1:4040 bun scripts/api-smoke.ts
import { LorxApiError, createLorxClient, unwrap } from "../src/api/client";

const origin = process.env.LORX_API ?? "http://127.0.0.1:4040";
const api = createLorxClient({ baseUrl: origin });

const health = unwrap(await api.GET("/api/v1/health"));
if (health.status !== "ok") throw new Error(`health is ${health.status}`);
console.log(`health: ${health.status}, ${health.database.backend}, instance ${health.instance_id}`);

try {
  unwrap(await api.GET("/api/v1/me"));
  throw new Error("expected /me to be 401 while signed out");
} catch (e) {
  if (!(e instanceof LorxApiError) || e.status !== 401 || e.code !== "unauthenticated") throw e;
  console.log(`me: ${e.status} ${e.code} (${e.requestId})`);
}
console.log("ok");
