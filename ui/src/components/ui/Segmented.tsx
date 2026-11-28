import { useRef } from "react";
import { radioKeyDown, radioTabIndex } from "./radioGroup";
import { SlidingPill } from "./SlidingPill";
import { Tooltip } from "./Tooltip";

export type SegmentOption<T extends string> = {
  value: T;
  label: string;
  disabled?: boolean;
  /** Pourquoi le choix est grisé (infobulle). */
  reason?: string;
};

const SIZES = {
  // Réglages denses (Inspector) : 11 px, retour à la ligne si la colonne est étroite.
  sm: {
    group: "flex flex-wrap gap-0.5 rounded-md bg-surface-raised",
    // Même gris que la pastille par défaut, sans l'ombre (le groupe est déjà surélevé).
    pill: "bg-secondary-hover",
    item: "rounded px-2 text-2xs",
  },
  // Écrans de réglages (export, dialogs) : 13 px, une seule ligne.
  md: {
    group: "inline-flex max-w-full field",
    pill: undefined,
    item: "truncate whitespace-nowrap rounded-md px-2.5 text-sm font-medium",
  },
  // Onglets d'un panneau (Scène, Inspector d'un texte) : toute la largeur, parts égales, arrondi lg.
  tabs: {
    group: "flex w-full rounded-lg bg-field",
    pill: "bg-surface-raised shadow-[var(--shadow-control)]",
    item: "min-w-0 flex-1 truncate whitespace-nowrap rounded-md px-1.5 text-sm font-medium",
  },
} as const;

/**
 * Contrôle segmenté (choix exclusif parmi 2 à 5 options courtes), la pastille glisse sous le
 * choix actif. Seul composant de ce genre de l'UI : ne pas en recopier un dans un panneau.
 */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  size = "md",
  label,
}: {
  value: T;
  onChange: (value: T) => void;
  options: SegmentOption<T>[];
  size?: keyof typeof SIZES;
  /** Nom accessible du groupe quand aucun libellé visible ne le précède. */
  label?: string;
}) {
  const group = useRef<HTMLDivElement>(null);
  const style = SIZES[size];
  const hasChecked = options.some((o) => o.value === value);
  return (
    <div
      ref={group}
      role="radiogroup"
      onKeyDown={radioKeyDown}
      aria-label={label}
      className={`relative p-0.5 ${style.group}`}
    >
      <SlidingPill container={group} active={value} className={style.pill} />
      {options.map((option, index) => {
        const button = (
          // biome-ignore lint/a11y/useSemanticElements: bouton segmenté stylé, rôle radio explicite
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={value === option.value}
            tabIndex={radioTabIndex(value === option.value, hasChecked, index === 0)}
            disabled={option.disabled}
            onClick={() => onChange(option.value)}
            className={`relative h-7 transition-colors duration-(--dur-fast) ease-(--ease-out) disabled:text-fg-subtle ${style.item} ${
              value === option.value ? "text-fg" : "text-fg-muted hover:text-fg"
            }`}
          >
            {option.label}
          </button>
        );
        return option.disabled && option.reason ? (
          <Tooltip key={option.value} label={option.reason}>
            <span>{button}</span>
          </Tooltip>
        ) : (
          button
        );
      })}
    </div>
  );
}
