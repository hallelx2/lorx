// Nothing at this address, or a private repository the visitor cannot see (the API answers 404 for
// both, so nothing leaks).
import Link from "next/link";
import { AppPage } from "@/module/app/components/AppPage";

export default function NotFound() {
  return (
    <AppPage page="not-found">
      <section className="errpage" data-od-id="error-state">
        <p className="eyebrow">404</p>
        <h1>There’s nothing here</h1>
        <p>No repository, branch, file or commit matches this address. It may have been renamed, moved or deleted, or the link has a typo. If it’s a private repository, you may need to sign in with a different account.</p>
        <Link href="/dashboard" className="btn pri">
          Go to your dashboard
        </Link>
      </section>
    </AppPage>
  );
}
