import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Command_Deserialize, Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { formatNumber } from "../../lib/format";
import {
  type AnimationPreset,
  type PresetKind,
  presetById,
  presetCommands,
  presetsOf,
  presetWindow,
} from "../../project/animationPresets";
import { run } from "../../project/dispatch";
import { playheadStore } from "../../project/playhead";
import {
  type AnimationOptions,
  DEFAULT_ANIMATION,
  isCascade,
  TEXT_ANIMATIONS,
  type TextAnimation,
} from "../../project/textPresets";
import { setPref, usePref } from "../../settings/prefs";
import { flicksToSeconds, secondsToFlicks } from "../../time";
import { PresetGrid, PresetSlider } from "../ui/PresetGrid";
import { endAnimationPreview, type PreviewWindow, showAnimationPreview } from "./animationPreview";
import { previewWindow, replaceAnimationCommands } from "./entryExit";

export type Side = "in" | "out" | "emphasis";

const KIND: Record<Side, PresetKind> = { in: "entry", out: "exit", emphasis: "emphasis" };

/** Sans animation et cascades de texte : le chemin des titres (`textPresets.ts`). */
const isTextAnimation = (id: string): id is TextAnimation =>
  (TEXT_ANIMATIONS as string[]).includes(id);

/**
 * Entrée, sortie et emphase en vignettes (audit 04, recommandation 2 ; 0.6 pour les préréglages
 * en JSON, `presets/animations.json`) : un clic pose des keyframes normales en une transaction
 * (annulable), qu'on affine ensuite dans « Keyframes et courbes ». Choisir une autre vignette
 * remplace l'animation de ce côté. Survol : aperçu dans le viewer. Les cascades (machine à
 * écrire, mots, lettres) ne s'offrent qu'au texte ; une emphase se pose à la tête de lecture.
 */
export function AnimationPresets({
  clips,
  sequence,
  sides = ["in", "out", "emphasis"],
}: {
  clips: Clip[];
  sequence: Sequence;
  /** Les grilles à montrer (une ligne de l'Inspector n'en montre qu'une). */
  sides?: Side[];
}) {
  const { t } = useTranslation();
  const duration = usePref<number>("animation.presetDuration");
  const [delay, setDelay] = useState(DEFAULT_ANIMATION.delay);
  const [last, setLast] = useState<Record<Side, string | null>>({
    in: null,
    out: null,
    emphasis: null,
  });
  const isText = clips.some((c) => c.source.type === "text");
  const cascades = TEXT_ANIMATIONS.filter((a) => isCascade(a) && isText);
  const options: AnimationOptions = { duration, delay };
  const ids = clips.map((c) => c.id).join("|");

  // biome-ignore lint/correctness/useExhaustiveDependencies: une nouvelle sélection oublie le dernier choix
  useEffect(() => {
    setLast({ in: null, out: null, emphasis: null });
    return endAnimationPreview;
  }, [ids]);

  /** Tête de lecture relative au clip (flicks). */
  const playheadIn = (clip: Clip) =>
    secondsToFlicks(playheadStore.get().seconds) - clip.timeline_start;
  const presetOf = (id: string, side: Side): AnimationPreset | null => {
    const found = presetById(id);
    return found && found.kind === KIND[side] ? found : null;
  };
  const commandsFor = (id: string, side: Side): Command_Deserialize[] =>
    clips.flatMap((clip) => {
      const preset = presetOf(id, side);
      if (preset)
        return presetCommands(clip, preset, sequence, { duration, playhead: playheadIn(clip) });
      if (side === "emphasis" || !isTextAnimation(id)) return [];
      return replaceAnimationCommands(clip, id, side, sequence.fps, options);
    });
  const windowOf = (clip: Clip, id: string, side: Side): PreviewWindow | null => {
    const preset = presetOf(id, side);
    if (!preset) {
      return side !== "emphasis" && isTextAnimation(id)
        ? previewWindow(clip, id, side, options)
        : null;
    }
    const { from, to } = presetWindow(clip, preset, duration, playheadIn(clip));
    const margin = secondsToFlicks(0.15);
    return {
      start: flicksToSeconds(clip.timeline_start + Math.max(0, from - margin)),
      end: flicksToSeconds(clip.timeline_start + Math.min(clip.duration, to + margin) - 1),
    };
  };
  const apply = (side: Side) => (id: string) => {
    const list = commandsFor(id, side);
    if (list.length === 0) return;
    void run("history.animateText", list).then((ok) => {
      if (ok) setLast((l) => ({ ...l, [side]: id }));
    });
  };
  const preview = (side: Side) => (id: string | null) => {
    const first = clips[0];
    if (id === null || !first) return endAnimationPreview();
    const window = windowOf(first, id, side);
    if (window) showAnimationPreview(commandsFor(id, side), window);
  };
  const itemsFor = (side: Side) => [
    ...(side === "emphasis" ? [] : [{ id: "none", label: tk("text.animations.none") }]),
    ...presetsOf(KIND[side]).map((p) => ({
      id: p.id,
      label: tk(`animationPresets.names.${p.id}`),
    })),
    ...(side === "emphasis"
      ? []
      : cascades.map((a) => ({ id: a, label: tk(`text.animations.${a}`) }))),
  ];

  const grids: Record<Side, { label: string; reverse: boolean }> = {
    in: { label: t("text.animations.entry"), reverse: false },
    out: { label: t("text.animations.exit"), reverse: true },
    emphasis: { label: t("animationPresets.emphasis"), reverse: false },
  };

  // Une seule grille (ligne Entrée, Sortie ou Emphase de l'Inspector) : pas de sous-titre.
  return (
    <div className="flex flex-col gap-2">
      {sides.map((side) => (
        <div key={side} className="flex flex-col gap-1.5">
          {sides.length > 1 && <h4 className="pl-1 text-2xs text-fg-muted">{grids[side].label}</h4>}
          <PresetGrid
            label={grids[side].label}
            items={itemsFor(side)}
            active={last[side]}
            reverse={grids[side].reverse}
            columns={3}
            onApply={apply(side)}
            onPreview={preview(side)}
          />
        </div>
      ))}
      <PresetSlider
        label={t("text.animations.duration")}
        value={duration}
        min={0.1}
        max={3}
        step={0.05}
        format={(v) => `${formatNumber(v, 2)} s`}
        onChange={(v) => setPref("animation.presetDuration", v)}
      />
      {isText && sides.some((s) => s !== "emphasis") && (
        <PresetSlider
          label={t("text.animations.delay")}
          value={delay}
          min={0.01}
          max={0.5}
          step={0.01}
          format={(v) => `${formatNumber(v, 2)} s`}
          onChange={setDelay}
        />
      )}
    </div>
  );
}
