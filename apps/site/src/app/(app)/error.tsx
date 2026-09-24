"use client";
// When an app page fails to render (most often: lorx-server is not answering, so the session
// cannot be confirmed), show the design's 500 screen in the app shell instead of Next's
// default page. "Try again" re-renders the page; the reference is Next's error digest, which
// the server log carries too.
import { useEffect } from "react";
import css from "@/module/app/styles/error";
import { Icon } from "@/module/app/components/Icon";

export default function AppError({ error, retry }: { error: Error & { digest?: string }; retry: () => void }) {
  useEffect(() => {
    console.error(error);
  }, [error]);
  const ref = error.digest ?? "";
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <section className="errpage" data-od-id="error-state">
          <div className="code-big" aria-hidden="true">
            500
          </div>
          <h1>Lorx hit an error loading this page</h1>
          <p className="l">It’s on our side, not yours. Your code and runs are safe: git storage and runners are separate from this page. Trying again usually works.</p>
          <div className="acts">
            <button className="btn btn-dark btn-s" onClick={() => retry()}>
              Try again
            </button>
            <a href="/dashboard" className="btn btn-ghost btn-s">
              Go to your dashboard
            </a>
          </div>
          {ref && (
            <div className="reqid">
              If it keeps happening, send us this: <code>{ref}</code>
              <button className="icon-btn sm" aria-label="Copy the reference" onClick={() => navigator.clipboard?.writeText(ref)}>
                <Icon id="d-copy" />
              </button>
            </div>
          )}
        </section>
      </main>
    </>
  );
}
