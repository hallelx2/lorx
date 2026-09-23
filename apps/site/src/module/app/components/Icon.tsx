/** A sprite icon, as the design's I(id, cls) helper renders it. */
export function Icon({ id, className }: { id: string; className?: string }) {
  return (
    <svg className={className} aria-hidden="true">
      <use href={`#${id}`} />
    </svg>
  );
}

export const ME = "/assets/people/men-32.jpg";
