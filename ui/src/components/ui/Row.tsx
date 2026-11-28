import type { ReactNode } from "react";
import { InfoIcon } from "./icons";
import { usePropLook } from "./propLook";
import { Tooltip } from "./Tooltip";

// Classes écrites en entier : Tailwind ne voit pas les noms construits.
const LABEL_WIDTH = {
  sm: "w-24",
  md: "w-28",
  lg: "w-32",
  xl: "w-36",
  "2xl": "w-40",
} as const;

export type RowProps = {
  label: ReactNode;
  children: ReactNode;
  /** Colonne des libellés : 96 px par défaut, plus large dans les dialogs. */
  labelWidth?: keyof typeof LABEL_WIDTH;
  /** `start` : libellé en haut, pour un contrôle sur plusieurs lignes. */
  align?: "center" | "start";
  gap?: "sm" | "md";
  /** Hauteur minimale : 28 px (Inspector) ou 32 px (dialogs, réglages). */
  size?: "sm" | "md";
  /** `label` : un clic sur le libellé donne le focus au contrôle (un seul contrôle enfant). */
  as?: "div" | "label";
  /** Mise en page du contrôle (ex. `flex items-center gap-1` pour plusieurs contrôles). */
  contentClassName?: string;
  className?: string;
};

/**
 * Une ligne de réglage : libellé à gauche, contrôle à droite. Seule mise en page « libellé +
 * contrôle » de l'UI (Inspector, export, dialogs) : ne pas en recopier une dans un panneau.
 */
export function Row({
  label,
  children,
  labelWidth = "sm",
  align = "center",
  gap = "sm",
  size = "sm",
  as: Tag = "div",
  contentClassName = "",
  className = "",
}: RowProps) {
  const propLook = usePropLook();
  return (
    <Tag
      className={`flex ${size === "md" ? "min-h-row" : "min-h-field py-0.5"} ${align === "start" ? "items-start" : "items-center"} ${gap === "md" ? "gap-3" : "gap-2"} text-sm text-fg-muted ${propLook ? "pl-1" : ""} ${className}`}
    >
      <span
        className={`${LABEL_WIDTH[labelWidth]} shrink-0 truncate ${align === "start" ? "pt-1" : ""}`}
      >
        {label}
      </span>
      <div className={`min-w-0 flex-1 text-fg ${contentClassName}`}>{children}</div>
    </Tag>
  );
}

/**
 * Réglage qui peut ne pas s'appliquer : grisé, avec la raison en infobulle derrière une icône
 * d'information (jamais caché, pour qu'on sache qu'il existe).
 */
export function Field({
  label,
  disabledReason,
  children,
  labelWidth = "2xl",
}: {
  label: string;
  disabledReason?: string | null;
  children: ReactNode;
  labelWidth?: keyof typeof LABEL_WIDTH;
}) {
  return (
    <div className="flex h-row items-center gap-2">
      <span
        className={`${LABEL_WIDTH[labelWidth]} shrink-0 truncate text-sm ${disabledReason ? "text-fg-subtle" : "text-fg-muted"}`}
      >
        {label}
      </span>
      <div className={`min-w-0 flex-1 ${disabledReason ? "pointer-events-none opacity-40" : ""}`}>
        {children}
      </div>
      {disabledReason ? (
        <Tooltip label={disabledReason}>
          <button type="button" aria-label={disabledReason} className="text-fg-muted">
            <InfoIcon size={14} aria-hidden />
          </button>
        </Tooltip>
      ) : (
        <span className="w-3.5" />
      )}
    </div>
  );
}
