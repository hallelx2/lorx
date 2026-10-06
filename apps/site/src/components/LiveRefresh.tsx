"use client";
// Keeps a server-rendered page current: subscribes to the API's event stream (Server-Sent Events
// through the site's same-origin /api/v1 proxy) and re-renders the page on the server when an
// event it cares about arrives. Bursts (a push that updates a request and then its
// mergeability, a run whose jobs all move at once) are folded into one refresh. EventSource
// reconnects by itself, sending Last-Event-ID, so nothing is missed across a dropped connection;
// `reset` means the server could not replay that far, which a refresh also covers.
//
// Used by change requests and by Actions (HAL-2182), which is why it lives here.
import { useRouter } from "next/navigation";
import { useEffect, useRef } from "react";

/** Topics one stream may carry (the API's limit). More are spread over several streams. */
const TOPICS_PER_STREAM = 50;

type Props = {
  /** `repo:<owner>/<name>`, `cr:<owner>/<name>#<n>` or `run:<owner>/<name>#<n>`. */
  topics: string[];
  /** Event names (kinds) that should refresh the page. */
  kinds: string[];
  /** Tells the page that an update arrived, e.g. to show "updated just now". */
  onEvent?: (kind: string) => void;
  /**
   * Without EventSource (a very old browser), refresh this often instead, in ms, while `active`.
   * Omitted: such a browser sees changes on the next navigation.
   */
  fallbackEvery?: number;
  /** Whether anything on the page can still change, for the fallback. */
  active?: boolean;
  /**
   * Refresh every `fallbackEvery` while `active` even with EventSource: for a page that could
   * only subscribe to some of what it shows (more repositories than one client may stream).
   */
  alsoPoll?: boolean;
};

export function LiveRefresh({ topics, kinds, onEvent, fallbackEvery, active = true, alsoPoll = false }: Props) {
  const router = useRouter();
  const timer = useRef<number | undefined>(undefined);
  const onEventRef = useRef(onEvent);
  onEventRef.current = onEvent;
  const key = topics.join(",");
  const kindKey = kinds.join(",");

  useEffect(() => {
    if ((typeof EventSource !== "undefined" && !alsoPoll) || !fallbackEvery || !active) return;
    const id = window.setInterval(() => router.refresh(), fallbackEvery);
    return () => window.clearInterval(id);
  }, [fallbackEvery, active, alsoPoll, router]);

  useEffect(() => {
    if (typeof EventSource === "undefined" || !key) return;
    const all = key.split(",");
    const chunks: string[][] = [];
    for (let i = 0; i < all.length; i += TOPICS_PER_STREAM) chunks.push(all.slice(i, i + TOPICS_PER_STREAM));
    const refresh = (kind: string) => {
      onEventRef.current?.(kind);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => router.refresh(), 250);
    };
    const streams = chunks.map((chunk) => {
      const es = new EventSource(`/api/v1/events?topics=${encodeURIComponent(chunk.join(","))}`, { withCredentials: true });
      const handlers = [...kindKey.split(","), "reset"].filter(Boolean).map((k) => {
        const h = () => refresh(k);
        es.addEventListener(k, h);
        return [k, h] as const;
      });
      // `revoked`: access ended. Stop listening; the next navigation shows what the visitor may see.
      const revoked = () => es.close();
      es.addEventListener("revoked", revoked);
      return { es, handlers, revoked };
    });
    const onVisible = () => {
      // Coming back to a tab whose stream was closed by the browser: catch up at once.
      if (document.visibilityState === "visible" && streams.some((s) => s.es.readyState === EventSource.CLOSED)) router.refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      for (const { es, handlers, revoked } of streams) {
        handlers.forEach(([k, h]) => es.removeEventListener(k, h));
        es.removeEventListener("revoked", revoked);
        es.close();
      }
      document.removeEventListener("visibilitychange", onVisible);
      window.clearTimeout(timer.current);
    };
  }, [key, kindKey, router]);

  return null;
}
