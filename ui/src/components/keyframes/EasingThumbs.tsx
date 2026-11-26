import { useState } from "react";
import type { Easing } from "../../bindings";
import { tk } from "../../i18n";
import { type EasingPreset, isPreset } from "../../project/easings";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";
import { curvePath, useBall } from "./EasingCurve";

/**
 * Courbes d'easing en vignettes (US-3.7, US-3.8, US-8.2) : chaque vignette DESSINE sa courbe
 * (`curvePath`, donc `ease` de `project/easings.ts`, la même formule que le moteur) et une bille
 * la parcourt au survol ou au focus (posée au bout avec le mouvement réduit). Groupe radio :
 * un seul arrêt de tabulation, flèches, Début et Fin pour choisir. Partagé par les keyframes,
 * les transitions et les animateurs de texte.
 */
export function EasingThumbs({
  label,
  presets,
  value,
  onPick,
  columns,
}: {
  /** Nom du groupe pour les lecteurs d'écran. */
  label: string;
  presets: EasingPreset[];
  /** Courbe actuelle ; `null` = aucune vignette cochée (sélection aux courbes différentes). */
  value: Easing | null;
  onPick: (easing: Easing) => void;
  /** Colonnes : rangées pleines (4 courbes en 2 × 2, 6 en 3 × 2, 8 en 4 × 2). */
  columns: 2 | 3 | 4;
}) {
  const checked = presets.map((p) => value != null && isPreset(value, p.easing));
  const any = checked.some(Boolean);
  return (
    <div
      role="radiogroup"
      aria-label={label}
      onKeyDown={radioKeyDown}
      className={`grid gap-1 ${COLUMNS[columns]}`}
    >
      {presets.map((p, i) => (
        <EasingThumb
          key={p.id}
          easing={p.easing}
          label={tk(`easings.names.${p.id}`)}
          selected={checked[i] ?? false}
          tabIndex={radioTabIndex(checked[i] ?? false, any, i === 0)}
          onPick={() => onPick(p.easing)}
        />
      ))}
    </div>
  );
}

const COLUMNS = { 2: "grid-cols-2", 3: "grid-cols-3", 4: "grid-cols-4" } as const;

const THUMB = { w: 60, h: 40, pad: 5 };

/** Vignette : la courbe, et une bille qui la parcourt au survol (ou au focus clavier). */
export function EasingThumb({
  easing,
  label,
  selected,
  tabIndex,
  onPick,
}: {
  easing: Easing;
  label: string;
  selected: boolean;
  tabIndex?: 0 | -1;
  onPick: () => void;
}) {
  const [hover, setHover] = useState(false);
  const ball = useBall(easing, hover, THUMB);
  return (
    // biome-ignore lint/a11y/useSemanticElements: vignette dessinée, rôle radio explicite
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      tabIndex={tabIndex}
      title={label}
      onClick={onPick}
      onPointerEnter={() => setHover(true)}
      onPointerLeave={() => setHover(false)}
      onFocus={() => setHover(true)}
      onBlur={() => setHover(false)}
      className={`press flex min-w-0 flex-col items-center gap-0.5 rounded-md p-1 transition-colors duration-(--dur-fast) ease-(--ease-out) ${
        selected
          ? "bg-accent-subtle text-fg"
          : "text-fg-muted hover:bg-surface-raised hover:text-fg"
      }`}
    >
      {/* Mise à l'échelle par le viewBox : la bille reste en unités de la courbe. */}
      <svg viewBox={`0 0 ${THUMB.w} ${THUMB.h}`} className="h-auto w-full max-w-15" aria-hidden>
        <path
          d={curvePath(easing, THUMB.w, THUMB.h, THUMB.pad)}
          className={`fill-none ${selected ? "stroke-accent" : "stroke-current"}`}
          strokeWidth={1.5}
        />
        <circle ref={ball} r={3} className="fill-fg" />
      </svg>
      {/* Deux lignes au plus, coupées aux syllabes : « Démarre lentement » reste lisible. */}
      <span className="line-clamp-2 w-full text-center text-2xs leading-tight hyphens-auto">
        {label}
      </span>
    </button>
  );
}
