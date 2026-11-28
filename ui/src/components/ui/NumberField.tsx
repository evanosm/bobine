import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { formatNumber, parseNumber } from "../../lib/format";
import { ResetIcon } from "./icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "./Menu";
import { usePropLook } from "./propLook";
import { Tooltip } from "./Tooltip";

/**
 * Champ numérique (knowledge/04) : chaque valeur s'édite de trois façons —
 * en tapant la valeur, en glissant sur le libellé (scrub), avec les flèches (Shift = pas ×10).
 * L'unité est toujours affichée ; « Réinitialiser » apparaît au survol si la valeur diffère
 * du défaut.
 *
 * La valeur n'est envoyée (`onCommit`, donc `dispatch`) qu'à la fin d'un glissement ou à la
 * validation : un glissement = une seule étape d'annulation.
 */
type Props = {
  label: string;
  /** `null` = valeurs différentes dans une sélection multiple. */
  value: number | null;
  unit: string;
  defaultValue: number;
  onCommit: (value: number) => void;
  step?: number;
  min?: number | undefined;
  max?: number | undefined;
  /** Décimales affichées. */
  precision?: number;
  /** Losange de keyframe, placé devant le libellé. */
  keyframe?: ReactNode;
  /** Propriété animée (V5) : libellé plus marqué ; le losange plein en accent suffit (rouge réservé). */
  animated?: boolean;
  /**
   * « Réinitialiser » en menu (V5, propriété animée) : chaque entrée est un choix (remettre la
   * valeur, supprimer toute l'animation). Absent : le bouton remet la valeur par défaut.
   */
  resetChoices?: { label: string; onSelect: () => void }[] | undefined;
  disabled?: boolean;
  /**
   * Aperçu pendant un glissement ou des flèches maintenues (une fois par image au plus), sans
   * transaction. `null` : fin sans changement, le viewer revient au projet.
   */
  onPreview?: ((value: number | null) => void) | undefined;
  /**
   * Champ court pour une grille à deux colonnes (cadre de l'Inspector) : libellé DANS le champ,
   * pas de bouton Réinitialiser (double-clic sur le libellé à la place).
   */
  compact?: boolean;
  /** Sélection multiple aux valeurs différentes : « Mixte » au lieu d'un tiret. */
  mixed?: boolean;
};

export function NumberField({
  label,
  value,
  unit,
  defaultValue,
  onCommit,
  step = 1,
  min,
  max,
  precision = 0,
  keyframe,
  animated = false,
  resetChoices,
  disabled,
  onPreview,
  compact = false,
  mixed = false,
}: Props) {
  const { t } = useTranslation();
  const propLook = usePropLook();
  const [draft, setDraft] = useState<string | null>(null);
  // Valeur en cours de glissement ou de flèches maintenues : validée en une seule étape.
  const [liveValue, setLiveValue] = useState<number | null>(null);
  const scrub = useRef<{ startX: number; startValue: number; moved: boolean } | null>(null);
  /** Valeur atteinte aux flèches, validée au relâchement de la touche ou au blur. */
  const stepped = useRef<number | null>(null);
  const previewFrame = useRef(0);
  const previewed = useRef(false);
  const inputRef = useRef<HTMLInputElement>(null);
  /** Échap vient d'annuler la saisie : le blur qui suit ne valide rien (audit panels-1). */
  const cancelled = useRef(false);

  const clamp = (v: number) =>
    Math.min(max ?? Number.POSITIVE_INFINITY, Math.max(min ?? Number.NEGATIVE_INFINITY, v));
  const round = (v: number) => Number(v.toFixed(precision));
  const shown = liveValue ?? value;
  const isMixed = mixed && shown == null;
  const text =
    draft ??
    (shown == null ? (isMixed ? t("inspector.mixed") : "—") : formatNumber(shown, precision));

  // Une nouvelle valeur venue du projet efface la saisie en cours.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `value` est justement le déclencheur
  useEffect(() => setDraft(null), [value]);
  useEffect(() => () => cancelAnimationFrame(previewFrame.current), []);

  const commit = (v: number) => {
    const next = round(clamp(v));
    if (next !== value) onCommit(next);
    return next !== value;
  };

  const preview = (v: number) => {
    if (!onPreview) return;
    cancelAnimationFrame(previewFrame.current);
    previewFrame.current = requestAnimationFrame(() => {
      previewed.current = true;
      onPreview(v);
    });
  };
  /** Fin d'un geste : valide `v` s'il change quelque chose, sinon efface l'aperçu. */
  const finish = (v: number | null) => {
    cancelAnimationFrame(previewFrame.current);
    const committed = v != null && commit(v);
    // Une transaction appliquée remplace l'aperçu ; sinon le viewer revient au projet.
    if (!committed && previewed.current) onPreview?.(null);
    previewed.current = false;
    setLiveValue(null);
  };

  const onLabelDown = (e: PointerEvent<HTMLSpanElement>) => {
    if (disabled || value == null) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    scrub.current = { startX: e.clientX, startValue: value, moved: false };
  };
  const onLabelMove = (e: PointerEvent<HTMLSpanElement>) => {
    const s = scrub.current;
    // Bouton relâché sans pointerup (capture perdue) : le glissement est fini.
    if (!s || (e.buttons & 1) === 0) return;
    const dx = e.clientX - s.startX;
    if (Math.abs(dx) > 2) s.moved = true;
    // Un pixel = un pas ; Shift = 10 pas, Alt = 1/10 de pas (réglage fin).
    const factor = e.shiftKey ? 10 : e.altKey ? 0.1 : 1;
    const next = round(clamp(s.startValue + dx * step * factor));
    setLiveValue(next);
    if (s.moved) preview(next);
  };
  const onLabelUp = () => {
    const s = scrub.current;
    scrub.current = null;
    if (s?.moved) finish(liveValue);
    else {
      finish(null);
      inputRef.current?.select();
    }
  };
  /** Capture perdue (Cmd+Tab, menu système) : on abandonne sans rien valider. */
  const onLabelCancel = () => {
    if (!scrub.current) return;
    scrub.current = null;
    finish(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      // Valeurs différentes dans la sélection : aucune base commune, les flèches ne font rien.
      if (value == null) return;
      const base = stepped.current ?? value;
      const delta = (e.key === "ArrowUp" ? 1 : -1) * step * (e.shiftKey ? 10 : 1);
      const next = round(clamp(base + delta));
      stepped.current = next;
      setDraft(null);
      setLiveValue(next);
      preview(next);
    } else if (e.key === "Enter") {
      e.currentTarget.blur();
    } else if (e.key === "Escape") {
      // Échap annule la saisie (le blur qui suit ne valide rien) sans fermer le dialogue parent.
      if (draft != null || stepped.current != null) e.stopPropagation();
      cancelled.current = true;
      stepped.current = null;
      finish(null);
      setDraft(null);
      e.currentTarget.blur();
    }
  };
  /** Flèche relâchée : toutes les répétitions de la touche font une seule étape. */
  const onKeyUp = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    const next = stepped.current;
    stepped.current = null;
    if (next != null) finish(next);
  };

  const onBlur = () => {
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
    if (stepped.current != null) {
      const next = stepped.current;
      stepped.current = null;
      finish(next);
    }
    if (draft == null) return;
    // Virgule décimale acceptée (saisie en français).
    const parsed = parseNumber(draft);
    setDraft(null);
    if (Number.isFinite(parsed)) commit(parsed);
  };

  const isDefault = value != null && Math.abs(value - defaultValue) < 10 ** -precision / 2;
  // Valeur modifiée (règle de knowledge/04, V0) : un point à côté du libellé et « Réinitialiser »
  // toujours visible. Une valeur par défaut ne montre rien.
  const modified = value != null && !isDefault;
  const field = (
    <input
      ref={inputRef}
      aria-label={label}
      // Valeur animée en accent (0.6-A) : la changer pose une keyframe (auto-key).
      className={`tabular min-w-[calc(4ch+0.75rem)] flex-1 bg-transparent px-1.5 text-right outline-none disabled:text-fg-subtle ${animated ? "text-accent" : "text-fg"}`}
      value={text}
      disabled={disabled}
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={onKeyDown}
      onKeyUp={onKeyUp}
      onBlur={onBlur}
      onFocus={(e) => e.currentTarget.select()}
    />
  );
  const input = isMixed ? <Tooltip label={t("inspector.mixedValues")}>{field}</Tooltip> : field;
  const scrubProps = {
    onPointerDown: onLabelDown,
    onPointerMove: onLabelMove,
    onPointerUp: onLabelUp,
    onPointerCancel: onLabelCancel,
    onLostPointerCapture: onLabelCancel,
  };

  const reset = () => {
    if (disabled) return;
    if (resetChoices?.[0]) resetChoices[0].onSelect();
    else if (!isDefault) onCommit(defaultValue);
  };

  // Ligne `.prop` (Scène) : libellé glissable à gauche, valeur en mono à droite, losange au bout.
  // Double-clic sur le libellé : valeur par défaut (clic droit sur une valeur animée : le menu).
  if (propLook) {
    return (
      <div className="grid h-prop min-w-0 grid-cols-[minmax(0,1fr)_auto_minmax(16px,auto)] items-center gap-2 pl-1">
        <Tooltip label={t("inspector.scrubHintCompact")}>
          {/* biome-ignore lint/a11y/noStaticElementInteractions: glisser et double-clic sont des raccourcis, la valeur se tape aussi dans le champ */}
          <span
            className={`min-w-0 cursor-ew-resize truncate ${disabled ? "text-fg-subtle" : animated ? "text-fg" : "text-fg-muted"}`}
            {...scrubProps}
            onDoubleClick={reset}
          >
            {label}
          </span>
        </Tooltip>
        <span className="flex h-field items-center rounded-sm transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-field focus-within:bg-field focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)] [&_input]:w-[8ch] [&_input]:min-w-0 [&_input]:flex-none [&_input]:px-1 [&_input]:font-mono [&_input]:text-2xs">
          {input}
          {unit && <small className="pr-1.5 font-mono text-2xs text-fg-subtle">{unit}</small>}
        </span>
        <span className="flex min-w-4 items-center justify-center">{keyframe}</span>
      </div>
    );
  }

  if (compact) {
    const scrubLabel = (
      // biome-ignore lint/a11y/noStaticElementInteractions: glisser et double-clic sont des raccourcis, la valeur se tape aussi dans le champ
      <span
        className={`min-w-0 cursor-ew-resize truncate pl-2.5 text-2xs ${animated ? "text-fg" : "text-fg-muted"}`}
        {...scrubProps}
        onDoubleClick={reset}
      >
        {label}
      </span>
    );
    return (
      <div className="flex h-row min-w-0 items-center gap-1">
        {keyframe !== undefined && (
          <span className="flex w-4 shrink-0 justify-center">{keyframe}</span>
        )}
        <div
          className={`flex h-field min-w-0 flex-1 items-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)] bg-field hover:bg-field-hover`}
        >
          <Tooltip label={t("inspector.scrubHintCompact")}>{scrubLabel}</Tooltip>
          {input}
          <span className="pr-1.5 text-2xs text-fg-muted">{unit}</span>
        </div>
      </div>
    );
  }

  return (
    <div className="group flex h-row items-center gap-2">
      <span className="flex w-4 shrink-0 justify-center">{keyframe}</span>
      <Tooltip label={t("inspector.scrubHint")}>
        <span
          className={`w-24 shrink-0 cursor-ew-resize truncate transition-colors duration-(--dur-fast) ease-(--ease-out) ${animated ? "text-fg" : "text-fg-muted"}`}
          {...scrubProps}
        >
          {label}
          {modified && (
            <span
              role="img"
              aria-label={t("inspector.modified")}
              className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle"
            />
          )}
        </span>
      </Tooltip>
      <div
        className={`flex h-field min-w-0 flex-1 items-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)] bg-field hover:bg-field-hover`}
      >
        {input}
        <span className="pr-1.5 text-2xs text-fg-muted">{unit}</span>
      </div>
      {resetChoices ? (
        <Menu>
          <Tooltip label={t("inspector.reset")}>
            <MenuTrigger asChild>
              <button
                type="button"
                aria-label={t("inspector.reset")}
                disabled={disabled}
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-sm text-fg-muted hover:text-fg"
              >
                <ResetIcon size={14} aria-hidden />
              </button>
            </MenuTrigger>
          </Tooltip>
          <MenuContent align="end">
            {resetChoices.map((choice) => (
              <MenuItem key={choice.label} onSelect={choice.onSelect}>
                {choice.label}
              </MenuItem>
            ))}
          </MenuContent>
        </Menu>
      ) : (
        <Tooltip label={t("inspector.reset")}>
          <button
            type="button"
            aria-label={t("inspector.reset")}
            disabled={disabled || isDefault}
            onClick={() => onCommit(defaultValue)}
            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-sm text-fg-muted transition-opacity duration-(--dur-fast) ease-(--ease-out) hover:text-fg focus-visible:opacity-100 disabled:invisible ${modified ? "opacity-100" : "opacity-0 group-hover:opacity-100"}`}
          >
            <ResetIcon size={14} aria-hidden />
          </button>
        </Tooltip>
      )}
    </div>
  );
}
