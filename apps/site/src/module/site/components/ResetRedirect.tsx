"use client";

import { useEffect } from "react";

/** Moves a reset link's token from this page's fragment to the sign-in page's reset step. */
export function ResetRedirect() {
  useEffect(() => {
    const token = /(?:^|[#&])token=([^&]+)/.exec(location.hash)?.[1];
    location.replace(token ? `/sign-in#reset=${token}` : "/sign-in");
  }, []);
  return (
    <main id="main" className="auth-wait">
      <p>Opening the reset page…</p>
      <noscript>
        <p>
          This page needs JavaScript. <a href="/sign-in">Go to sign in</a>.
        </p>
      </noscript>
    </main>
  );
}
