"use client";
// When an app page fails to render (most often: lorx-server is not answering, so the session
// cannot be confirmed), say so in the app shell instead of Next's
// default page. "Try again" re-renders the page; the reference is Next's error digest, which
// the server log carries too.
import { useEffect } from "react";
import { Ico } from "@/module/app/components/Ico";

export default function AppError({ error, retry }: { error: Error & { digest?: string }; retry: () => void }) {
  useEffect(() => {
    console.error(error);
  }, [error]);
  const ref = error.digest ?? "";
  return (
    <main id="main" className="main">
      <section className="errpage" data-od-id="error-state">
        <p className="eyebrow">500</p>
        <h1>Lorx hit an error loading this page</h1>
        <p>It’s on our side, not yours. Your code and runs are safe: git storage and runners are separate from this page. Trying again usually works.</p>
        <div className="acts">
          <button type="button" className="btn pri" onClick={() => retry()}>
            Try again
          </button>
          <a href="/dashboard" className="btn ghost">
            Go to your dashboard
          </a>
        </div>
        {ref ? (
          <p className="reqid">
            If it keeps happening, send us this: <code>{ref}</code>
            <button type="button" className="iconbtn" aria-label="Copy the reference" onClick={() => navigator.clipboard?.writeText(ref)}>
              <Ico n="copy" />
            </button>
          </p>
        ) : null}
      </section>
    </main>
  );
}
