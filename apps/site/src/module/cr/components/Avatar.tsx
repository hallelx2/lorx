// Accounts have no pictures in the API yet, so each shows its initial on a tint, the way the
// design draws an agent's avatar. The hue comes from the name, so a person keeps one colour.

function hue(name: string): number {
  let h = 0;
  for (const c of name) h = (h * 31 + c.codePointAt(0)!) % 360;
  return h;
}

type Props = { name?: string | null; size?: number; radius?: number; ring?: boolean; className?: string };

export function Initial({ name, size = 20, radius, ring, className }: Props) {
  const n = name || "?";
  return (
    <span
      className={className}
      aria-hidden="true"
      title={name ?? undefined}
      style={{
        display: "inline-grid",
        placeItems: "center",
        flex: "none",
        width: `${size}px`,
        height: `${size}px`,
        borderRadius: radius !== undefined ? `${radius}px` : "50%",
        background: `oklch(0.9 0.05 ${hue(n)})`,
        color: `oklch(0.35 0.08 ${hue(n)})`,
        font: `600 ${Math.round(size * 0.45)}px var(--font)`,
        textTransform: "uppercase",
        boxShadow: ring ? "0 0 0 4px var(--bg)" : undefined,
      }}
    >
      {n.slice(0, 1)}
    </span>
  );
}
