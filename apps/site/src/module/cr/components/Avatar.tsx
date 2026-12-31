// Accounts have no pictures in the API yet: each shows its initial, as the design draws people.
type Props = { name?: string | null; size?: number; ring?: boolean; className?: string };

export function Initial({ name, size = 20, ring, className }: Props) {
  return (
    <span
      className={className ? `av ${className}` : "av"}
      aria-hidden="true"
      title={name ?? undefined}
      style={{ width: size, height: size, fontSize: Math.round(size * 0.45), boxShadow: ring ? "0 0 0 4px var(--bg)" : undefined }}
    >
      {(name || "?").slice(0, 1).toUpperCase()}
    </span>
  );
}
