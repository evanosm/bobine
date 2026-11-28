import type { ReactNode } from "react";
import { radioKeyDown, radioTabIndex } from "./radioGroup";
import { Tooltip } from "./Tooltip";

export type TileItem<T extends string | number> = {
  id: T;
  /** Nom (infobulle et lecteur d'écran). */
  label: string;
  /** Ce que la vignette montre : « Aa » stylé, courbe, image rendue, valeur courte. */
  content: ReactNode;
};

const COLUMNS = { 3: "grid-cols-3", 4: "grid-cols-4", 5: "grid-cols-5" } as const;

/**
 * Vignettes de réglage (Scène, règle 6) : tuiles 54 px, rayon lg, fond `surface-raised`, la
 * tuile choisie cernée de 2 px d'accent. Choix exclusif au clavier (flèches). Mêmes tuiles que
 * les styles d'un texte : fondus, vitesses, préréglages d'effets.
 */
export function Tiles<T extends string | number>({
  label,
  items,
  active,
  onPick,
  columns = 4,
  thumbs = false,
}: {
  label: string;
  items: TileItem<T>[];
  /** `null` : aucune ne correspond (sélection mêlée ou réglage libre). */
  active: T | null;
  onPick: (id: T) => void;
  columns?: keyof typeof COLUMNS;
  /** Images rendues (16:9, sans hauteur fixe) avec leur nom dessous, comme dans les tiroirs. */
  thumbs?: boolean;
}) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      onKeyDown={radioKeyDown}
      className={`grid ${COLUMNS[columns]} gap-2 py-1`}
    >
      {items.map((item, index) => (
        <div key={item.id} className="flex min-w-0 flex-col gap-1">
          <Tooltip label={item.label}>
            {/* biome-ignore lint/a11y/useSemanticElements: vignette stylée, rôle radio explicite */}
            <button
              type="button"
              role="radio"
              aria-checked={active === item.id}
              aria-label={item.label}
              tabIndex={radioTabIndex(active === item.id, active !== null, index === 0)}
              onClick={() => onPick(item.id)}
              className={`press flex ${thumbs ? "" : "h-tile"} min-w-0 flex-col items-center justify-center gap-1 overflow-hidden rounded-lg bg-surface-raised text-fg transition-shadow duration-(--dur-fast) ease-(--ease-out) ${
                active === item.id
                  ? "shadow-[0_0_0_2px_var(--color-accent)]"
                  : "hover:shadow-[inset_0_0_0_1px_var(--color-border-strong)]"
              }`}
            >
              {item.content}
            </button>
          </Tooltip>
          {thumbs && (
            <span aria-hidden className="truncate text-center text-2xs text-fg-muted">
              {item.label}
            </span>
          )}
        </div>
      ))}
    </div>
  );
}
