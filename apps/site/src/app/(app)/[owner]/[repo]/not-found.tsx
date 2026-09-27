// A repository, ref, path or commit that is not there, or a private repository the visitor
// cannot see (the API answers 404 for both, so nothing leaks). The design's 404 screen
// (error.html), without its sample path and suggestions.
import Link from "next/link";
import css from "@/module/app/styles/error";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";

export default function RepoNotFound() {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <section className="errpage" data-od-id="error-state">
          <div className="code-big" aria-hidden="true">
            404
          </div>
          <h1>There&apos;s nothing here</h1>
          <p className="l">
            No repository, branch, file or commit matches this address. It may have been renamed, moved or deleted, or the link has a typo. If it&apos;s a private
            repository, you may need to sign in with a different account.
          </p>
          <div className="acts">
            <Link href="/dashboard" className="btn btn-dark btn-s">
              Go to your dashboard
            </Link>
          </div>
        </section>
      </main>
      {/* the shell's menus, theme and shortcuts only: the design's "error" script would fill in its sample page */}
      <AppPageBehaviors page="not-found" body={{ nav: "" }} />
    </>
  );
}
