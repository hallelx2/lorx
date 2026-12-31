import { ago, exact } from "../format";

/**
 * How long ago something happened, in a client component. It is worked out from the clock, and the
 * visitor's is never the server's, so the server's words stand until the next render: without
 * that, "3s ago" against "4s ago" makes React throw the page's HTML away (error 418).
 */
export function When({ at }: { at: string }) {
  return (
    <span title={exact(at)} suppressHydrationWarning>
      {ago(at)}
    </span>
  );
}
