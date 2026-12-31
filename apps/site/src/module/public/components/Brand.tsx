import Link from "next/link";

export function Brand({ href = "/" }: { href?: string }) {
  return (
    <Link className="brand" href={href}>
      <svg viewBox="0 0 48 48" width="28" height="28" aria-hidden="true">
        <path d="M9 7 H18 V29 H27 V22 H39 V38 H16 A7 7 0 0 1 9 31 Z" fill="var(--ink)" />
        <rect x="27" y="10" width="12" height="9" rx="1.5" fill="var(--green)" />
      </svg>
      <span>Lorx</span>
    </Link>
  );
}
