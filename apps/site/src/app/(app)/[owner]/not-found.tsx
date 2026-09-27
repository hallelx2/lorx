// A 404 under /{owner} (an account or a repository that does not exist, or that you may not
// see), in the design's error layout (design-source/site/error.html) inside the app shell.
import Link from "next/link";
import css from "@/module/app/styles/error";
import { AppPageBehaviors } from "@/module/app/behaviors/AppPageBehaviors";

export default function NotFound() {
  return (
    <>
      <style dangerouslySetInnerHTML={{ __html: css }} />
      <main id="main" className="wrap page">
        <section className="errpage" data-od-id="error-state">
          <div className="code-big" aria-hidden="true">
            404
          </div>
          <h1>There’s nothing here</h1>
          <p className="l">
            No account or repository by that name, or the link has a typo. If it’s a private repository, you may need to sign in with a different account.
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
