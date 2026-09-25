/**
 * An account's initial in a tinted circle (or rounded square), standing in for an avatar: the
 * API has no avatar field yet, and a stock photo would show someone who is not the account.
 */
export function Monogram({ name, size, radius = "50%", className }: { name: string; size: number; radius?: string; className?: string }) {
  const initial = (name.trim()[0] ?? "?").toUpperCase();
  return (
    <span
      className={className}
      aria-hidden="true"
      style={{
        width: size,
        height: size,
        flex: "none",
        borderRadius: radius,
        display: "grid",
        placeItems: "center",
        background: "var(--tint-2)",
        color: "var(--ink-2)",
        font: `700 ${Math.max(10, Math.round(size * 0.42))}px var(--font)`,
        lineHeight: 1,
      }}
    >
      {initial}
    </span>
  );
}
