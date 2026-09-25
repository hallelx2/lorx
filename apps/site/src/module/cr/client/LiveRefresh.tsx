"use client";
// Keeps a server-rendered page current: subscribes to the API's event stream (Server-Sent Events
// through the site's same-origin /api/v1 proxy) and re-renders the page on the server when an
// event it cares about arrives. Bursts (a push that updates a request and then its
// mergeability) are folded into one refresh. EventSource reconnects by itself, sending
// Last-Event-ID, so nothing is missed across a dropped connection; `reset` means the server
// could not replay that far, which a refresh also covers.
import { useRouter } from "next/navigation";
import { useEffect, useRef } from "react";

type Props = {
  /** `repo:<owner>/<name>` or `cr:<owner>/<name>#<n>`. */
  topics: string[];
  /** Event names (kinds) that should refresh the page. */
  kinds: string[];
  /** Tells the page that an update arrived, e.g. to show "updated just now". */
  onEvent?: (kind: string) => void;
};

export function LiveRefresh({ topics, kinds, onEvent }: Props) {
  const router = useRouter();
  const timer = useRef<number | undefined>(undefined);
  const onEventRef = useRef(onEvent);
  onEventRef.current = onEvent;
  const key = topics.join(",");
  const kindKey = kinds.join(",");

  useEffect(() => {
    if (typeof EventSource === "undefined") return;
    const es = new EventSource(`/api/v1/events?topics=${encodeURIComponent(key)}`, { withCredentials: true });
    const refresh = (kind: string) => {
      onEventRef.current?.(kind);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => router.refresh(), 250);
    };
    const handlers = [...kindKey.split(","), "reset"].filter(Boolean).map((k) => {
      const h = () => refresh(k);
      es.addEventListener(k, h);
      return [k, h] as const;
    });
    // `revoked`: access ended. Stop listening; the next navigation shows what the visitor may see.
    const revoked = () => es.close();
    es.addEventListener("revoked", revoked);
    const onVisible = () => {
      // Coming back to a tab whose stream was closed by the browser: catch up at once.
      if (document.visibilityState === "visible" && es.readyState === EventSource.CLOSED) router.refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      handlers.forEach(([k, h]) => es.removeEventListener(k, h));
      es.removeEventListener("revoked", revoked);
      document.removeEventListener("visibilitychange", onVisible);
      window.clearTimeout(timer.current);
      es.close();
    };
  }, [key, kindKey, router]);

  return null;
}
