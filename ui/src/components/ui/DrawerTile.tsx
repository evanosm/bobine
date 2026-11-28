import type { ComponentProps, ReactNode } from "react";

/**
 * Vignette d'un tiroir d'ajout (Scène, 0.6.1) : l'image (rendue sur le plan en cours) aux coins
 * de 12 px, le nom dessous. `data-drawer-tile` : c'est elle qui se soulève quand on la glisse
 * (`DragLift`). Un clic pose à la tête de lecture, un glissé là où on lâche (geste du panneau).
 */
export function DrawerTile({
  label,
  thumb,
  className = "",
  ...button
}: ComponentProps<"button"> & { label: string; thumb: ReactNode }) {
  return (
    <button
      type="button"
      data-drawer-tile
      aria-label={label}
      {...button}
      className={`press group flex min-w-0 touch-none flex-col gap-1.5 text-left disabled:opacity-40 ${className}`}
    >
      <span className="block overflow-hidden rounded-lg ring-1 ring-border group-hover:ring-border-strong group-focus-visible:ring-2 group-focus-visible:ring-accent">
        {thumb}
      </span>
      <span className="truncate px-0.5 text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) group-hover:text-fg">
        {label}
      </span>
    </button>
  );
}
