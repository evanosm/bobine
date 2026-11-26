import { type KeyboardEvent, type ReactNode, useRef, useState } from "react";
import "./animated.css";
import { CheckIcon } from "./icons";

/**
 * Grille de préréglages en vignettes (audit du 2026-11-24, lot B « un clic avec aperçu »).
 * Sert aux entrées et sorties, aux mouvements de caméra, aux comportements ; les lots texte,
 * transitions et effets peuvent la reprendre telle quelle.
 *
 * Contrat :
 * - `items` : `{ id, label, hint?, thumb?, disabled? }`. `thumb` est libre ; à défaut, une
 *   `PresetThumb` animée de mouvement `id` (voir `animated.css` pour les mouvements connus).
 * - `onApply(id)` : au clic, à Entrée ou à Espace. UNE transaction (`run`) par appel, annulable.
 *   Pas de bouton « Appliquer ».
 * - `onPreview(id | null)` : facultatif. Survol ou focus clavier d'une vignette ; `null` quand
 *   le pointeur ou le focus quitte la grille. Typiquement `commands.showInViewer(transaction)`
 *   (rien dans l'historique), comme `previewEffect`.
 * - `active` : vignette marquée comme choisie (anneau, `aria-pressed`).
 * - `intensity` : curseur facultatif sous la grille (amplitude, durée…), rendu tel quel.
 * - Clavier : une seule vignette dans l'ordre de tabulation, flèches pour se déplacer (avec
 *   aperçu), Début et Fin, Entrée ou Espace pour appliquer.
 * - Mouvement : la vignette rejoue son mouvement au survol (transform et opacité), s'enfonce à
 *   l'appui, une coche brève confirme l'application. Coupé avec prefers-reduced-motion et
 *   pendant la lecture (règles globales de tokens.css).
 */
export type PresetGridItem = {
  id: string;
  label: string;
  /** Infobulle (description du mouvement). */
  hint?: string;
  thumb?: ReactNode;
  disabled?: boolean;
};

export type PresetGridProps = {
  /** Nom du groupe pour les lecteurs d'écran (« Entrée », « Mouvements »). */
  label: string;
  items: PresetGridItem[];
  onApply: (id: string) => void;
  onPreview?: ((id: string | null) => void) | undefined;
  active?: string | null | undefined;
  columns?: 3 | 4 | 5;
  /** Les vignettes de sortie rejouent leur mouvement à l'envers. */
  reverse?: boolean;
  disabled?: boolean;
  intensity?: ReactNode;
};

const COLUMNS = { 3: "grid-cols-3", 4: "grid-cols-4", 5: "grid-cols-5" } as const;

/** Index suivant d'une navigation au clavier dans une grille de `columns` colonnes. */
export function nextIndex(key: string, index: number, count: number, columns: number): number {
  switch (key) {
    case "ArrowRight":
      return Math.min(count - 1, index + 1);
    case "ArrowLeft":
      return Math.max(0, index - 1);
    case "ArrowDown":
      return index + columns < count ? index + columns : index;
    case "ArrowUp":
      return index - columns >= 0 ? index - columns : index;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return index;
  }
}

export function PresetGrid({
  label,
  items,
  onApply,
  onPreview,
  active = null,
  columns = 4,
  reverse = false,
  disabled = false,
  intensity,
}: PresetGridProps) {
  const [focusIndex, setFocusIndex] = useState(() =>
    Math.max(
      0,
      items.findIndex((i) => i.id === active),
    ),
  );
  // Coche de confirmation : clé changée à chaque application pour rejouer le petit rebond.
  const [applied, setApplied] = useState<{ id: string; n: number } | null>(null);
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const previewing = useRef(false);

  const preview = (id: string | null) => {
    if (!onPreview) return;
    if (id === null && !previewing.current) return;
    previewing.current = id !== null;
    onPreview(id);
  };
  const apply = (id: string) => {
    setApplied((a) => ({ id, n: (a?.n ?? 0) + 1 }));
    onApply(id);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const next = nextIndex(e.key, focusIndex, items.length, columns);
    if (next === focusIndex) return;
    e.preventDefault();
    setFocusIndex(next);
    buttons.current[next]?.focus();
  };

  return (
    <div className="flex flex-col gap-2">
      {/* biome-ignore lint/a11y/useSemanticElements: grille de boutons ; un fieldset casserait la mise en page */}
      <div
        role="group"
        aria-label={label}
        className={`grid ${COLUMNS[columns]} gap-1`}
        onKeyDown={onKeyDown}
        onPointerLeave={() => preview(null)}
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) preview(null);
        }}
      >
        {items.map((item, index) => {
          const off = disabled || item.disabled;
          const pressed = item.id === active;
          return (
            <button
              key={item.id}
              ref={(el) => {
                buttons.current[index] = el;
              }}
              type="button"
              title={item.hint ?? item.label}
              aria-pressed={pressed}
              disabled={off}
              tabIndex={index === focusIndex ? 0 : -1}
              onPointerEnter={() => preview(item.id)}
              onFocus={() => {
                setFocusIndex(index);
                preview(item.id);
              }}
              onClick={() => apply(item.id)}
              className="preset-tile no-press group relative flex min-w-0 flex-col items-center gap-1 rounded-md p-1 text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-surface-raised hover:text-fg disabled:pointer-events-none disabled:opacity-40 aria-pressed:text-fg"
            >
              <span className="relative flex w-full">
                {item.thumb ?? <PresetThumb motion={item.id} reverse={reverse} />}
                <span
                  aria-hidden
                  className="preset-ring pointer-events-none absolute inset-0 rounded-sm shadow-[inset_0_0_0_1.5px_var(--color-accent)]"
                />
                {applied?.id === item.id && (
                  <span
                    key={applied.n}
                    aria-hidden
                    className="check-pop absolute top-0.5 right-0.5 flex h-3.5 w-3.5 items-center justify-center rounded-full bg-accent text-white"
                  >
                    <CheckIcon size={10} />
                  </span>
                )}
              </span>
              <span className="w-full truncate text-center text-2xs">{item.label}</span>
            </button>
          );
        })}
      </div>
      {intensity}
    </div>
  );
}

/** Curseur d'une grille (amplitude, durée) : à passer dans `intensity`. */
export function PresetSlider({
  label,
  value,
  min,
  max,
  step,
  format,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format: (value: number) => string;
  onChange: (value: number) => void;
}) {
  return (
    <label className="flex h-7 items-center gap-2 text-sm text-fg-muted">
      <span className="w-20 shrink-0 truncate">{label}</span>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="min-w-0 flex-1 accent-accent"
      />
      <span className="tabular w-10 text-right text-2xs text-fg-muted">{format(value)}</span>
    </label>
  );
}

/** Sujets dessinés dans une vignette : un titre (barres), une image, une forme. */
const TEXT_MOTIONS = new Set(["typewriter", "cascadeWords", "cascadeLetters"]);
const PICTURE_MOTIONS = new Set([
  "dolly_in",
  "dolly_out",
  "push_in",
  "pan_left",
  "pan_right",
  "tilt_up",
  "tilt_down",
  "crane_up",
  "ken_burns",
  "punch_in",
]);

/**
 * Vignette animée par défaut : un cadre d'écran et un sujet qui rejoue le mouvement `motion`
 * au survol (classes de `animated.css`). Mouvement inconnu : sujet immobile.
 */
export function PresetThumb({ motion, reverse = false }: { motion: string; reverse?: boolean }) {
  const units = motion === "cascadeLetters" ? 5 : 3;
  return (
    <span
      data-motion={motion}
      data-reverse={reverse}
      className="preset-thumb relative flex aspect-[16/10] w-full items-center justify-center overflow-hidden rounded-sm bg-bg shadow-[inset_0_0_0_1px_var(--color-border)]"
    >
      {PICTURE_MOTIONS.has(motion) ? (
        <span className="preset-subject relative h-full w-full bg-surface-raised">
          <span className="absolute right-[22%] top-[22%] h-[22%] aspect-square rounded-full bg-accent/70" />
          <span className="absolute bottom-0 left-[10%] h-[45%] w-[55%] rounded-t-full bg-fg-subtle/50" />
        </span>
      ) : TEXT_MOTIONS.has(motion) ? (
        <span className="preset-subject flex items-end gap-[6%] px-[18%]">
          {Array.from({ length: units }, (_, i) => (
            <i
              // biome-ignore lint/suspicious/noArrayIndexKey: barres décoratives fixes
              key={i}
              className={`block rounded-[1px] bg-fg-muted ${units === 5 ? "h-1.5 w-1" : "h-1.5 w-2.5"}`}
            />
          ))}
        </span>
      ) : (
        <span
          className={`preset-subject block h-[38%] w-[46%] rounded-sm ${motion === "none" ? "bg-fg-subtle/40" : "bg-fg-muted"}`}
        />
      )}
    </span>
  );
}
