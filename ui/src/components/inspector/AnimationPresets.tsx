import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { formatNumber } from "../../lib/format";
import { run } from "../../project/dispatch";
import {
  type AnimationOptions,
  DEFAULT_ANIMATION,
  isCascade,
  TEXT_ANIMATIONS,
  type TextAnimation,
} from "../../project/textPresets";
import { setPref, usePref } from "../../settings/prefs";
import { PresetGrid, PresetSlider } from "../ui/PresetGrid";
import { endAnimationPreview, showAnimationPreview } from "./animationPreview";
import { previewWindow, replaceAnimationCommands } from "./entryExit";

type Side = "in" | "out";

/**
 * Entrée et sortie en vignettes (audit 04, recommandation 2) : un clic pose des keyframes
 * normales en une transaction (annulable), qu'on affine ensuite dans « Keyframes et courbes ».
 * Choisir une autre vignette remplace l'animation de ce côté. Survol : aperçu dans le viewer.
 * Les cascades (machine à écrire, mots, lettres) ne s'offrent qu'au texte.
 */
export function AnimationPresets({ clips, sequence }: { clips: Clip[]; sequence: Sequence }) {
  const { t } = useTranslation();
  const duration = usePref<number>("animation.presetDuration");
  const [delay, setDelay] = useState(DEFAULT_ANIMATION.delay);
  const [last, setLast] = useState<Record<Side, TextAnimation | null>>({ in: null, out: null });
  const isText = clips.some((c) => c.source.type === "text");
  const choices = TEXT_ANIMATIONS.filter((a) => isText || !isCascade(a));
  const options: AnimationOptions = { duration, delay };
  const ids = clips.map((c) => c.id).join("|");

  // biome-ignore lint/correctness/useExhaustiveDependencies: une nouvelle sélection oublie le dernier choix
  useEffect(() => {
    setLast({ in: null, out: null });
    return endAnimationPreview;
  }, [ids]);

  const commandsFor = (animation: TextAnimation, side: Side) =>
    clips.flatMap((clip) => replaceAnimationCommands(clip, animation, side, sequence.fps, options));
  const apply = (side: Side) => (id: string) => {
    const animation = id as TextAnimation;
    const list = commandsFor(animation, side);
    if (list.length === 0) return;
    void run("history.animateText", list).then((ok) => {
      if (ok) setLast((l) => ({ ...l, [side]: animation }));
    });
  };
  const preview = (side: Side) => (id: string | null) => {
    const first = clips[0];
    if (id === null || !first) return endAnimationPreview();
    const animation = id as TextAnimation;
    showAnimationPreview(
      commandsFor(animation, side),
      previewWindow(first, animation, side, options),
    );
  };
  const items = choices.map((a) => ({ id: a, label: tk(`text.animations.${a}`) }));

  return (
    <div className="flex flex-col gap-2 pl-5.5">
      <span className="text-2xs text-fg-muted">{t("text.animations.entry")}</span>
      <PresetGrid
        label={t("text.animations.entry")}
        items={items}
        active={last.in}
        onApply={apply("in")}
        onPreview={preview("in")}
      />
      <span className="text-2xs text-fg-muted">{t("text.animations.exit")}</span>
      <PresetGrid
        label={t("text.animations.exit")}
        items={items}
        active={last.out}
        reverse
        onApply={apply("out")}
        onPreview={preview("out")}
        intensity={
          <>
            <PresetSlider
              label={t("text.animations.duration")}
              value={duration}
              min={0.1}
              max={3}
              step={0.05}
              format={(v) => `${formatNumber(v, 2)} s`}
              onChange={(v) => setPref("animation.presetDuration", v)}
            />
            {isText && (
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
          </>
        }
      />
      <p className="text-2xs text-fg-subtle">{t("text.animations.replaceHint")}</p>
    </div>
  );
}
