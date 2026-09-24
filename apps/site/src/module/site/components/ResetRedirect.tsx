"use client";

import { useEffect } from "react";

/** Moves a reset link's token from this page's fragment to the sign-in page's reset step. */
export function ResetRedirect() {
  useEffect(() => {
    const token = /(?:^|[#&])token=([^&]+)/.exec(location.hash)?.[1];
    location.replace(token ? `/register#reset=${token}` : "/register#signin");
  }, []);
  return (
    <main id="main" style={{ padding: "96px 24px", textAlign: "center" }}>
      <p>Opening the reset page…</p>
      <noscript>
        <p>
          This page needs JavaScript. <a href="/register#signin">Go to sign in</a>.
        </p>
      </noscript>
    </main>
  );
}
