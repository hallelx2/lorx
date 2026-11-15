import { defineCloudflareConfig } from "@opennextjs/cloudflare";
import staticAssetsIncrementalCache from "@opennextjs/cloudflare/overrides/incremental-cache/static-assets-incremental-cache";

// Pages rendered at build time (docs, marketing, llms.txt) are served from the Worker's static
// assets. Nothing on the site revalidates on a timer or on demand, so no writable cache is needed;
// everything else renders per request.
export default defineCloudflareConfig({
  incrementalCache: staticAssetsIncrementalCache,
  enableCacheInterception: true,
});
