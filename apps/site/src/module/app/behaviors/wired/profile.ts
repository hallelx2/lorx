// The live profile (views/LiveProfileView.tsx) is rendered on the server from the API; its tabs
// are the shell's [data-utabs] behaviour. This replaces the design's script, which drew sample
// repositories and a made-up contribution calendar.
import type { PageTimers } from "@/lib/wire-page";

export default function init(_timers: PageTimers) {}
