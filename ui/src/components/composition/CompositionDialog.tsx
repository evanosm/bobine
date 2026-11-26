import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Command_Deserialize,
  type ConformStrategy,
  commands,
  type Rational,
} from "../../bindings";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import {
  CONFORM_STRATEGIES,
  FORMAT_PRESETS,
  type FormatPreset,
  formatRate,
  ratioLabel,
  settingsCommand,
} from "../../project/compositions";
import { run, translateCommandError } from "../../project/dispatch";
import { highlightClips } from "../../project/proposal";
import { useSequence } from "../../project/useProject";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { FrameRateField } from "./FrameRateField";

/** Dialog « Réglages de la composition » ouvert (palette, menu, badge de format). */
export const compositionDialogStore = createStore(false);

/** Aperçu du changement : clips adaptés, coupes qui bougent, ou l'erreur qui l'empêche. */
type Impact = { clips: number; cuts: number; error: string | null };

/**
 * Réglages de la composition (V1, knowledge/12) : format et cadence modifiables à tout moment,
 * en UNE transaction annulable. Le dialog annonce ce qui va bouger (clips adaptés, coupes
 * réalignées sur la nouvelle grille d'images) et surligne les clips concernés sur la timeline.
 */
export function CompositionDialog() {
  const open = useStore(compositionDialogStore);
  const sequence = useSequence();
  if (!open || !sequence) return null;
  return <CompositionForm key={sequence.id} />;
}

function CompositionForm() {
  const { t, i18n } = useTranslation();
  const sequence = useSequence();
  const [width, setWidth] = useState(sequence?.width ?? 1920);
  const [height, setHeight] = useState(sequence?.height ?? 1080);
  const [fps, setFps] = useState<Rational>(sequence?.fps ?? { num: 30, den: 1 });
  const [conform, setConform] = useState<ConformStrategy>("fit");
  const [impact, setImpact] = useState<Impact>({ clips: 0, cuts: 0, error: null });

  const change: Command_Deserialize[] = sequence
    ? settingsCommand(sequence, { width, height, fps, conform })
    : [];
  const key = JSON.stringify(change);
  const sizeChanged = !!sequence && (width !== sequence.width || height !== sequence.height);
  const hasClips = !!sequence?.tracks.some((t) => t.clips.length > 0);

  // Aperçu (dry-run) à chaque changement : rien n'est appliqué.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la commande
  useEffect(() => {
    let cancelled = false;
    if (change.length === 0) {
      setImpact({ clips: 0, cuts: 0, error: null });
      highlightClips([], 0);
      return;
    }
    const preview = commands.preview({ label: "", origin: "user", commands: change });
    const cuts = commands.countMovedCuts(fps);
    void Promise.all([preview, cuts])
      .then(([diff, moved]) => {
        if (cancelled) return;
        const fpsChanged = sequence
          ? fps.num * sequence.fps.den !== sequence.fps.num * fps.den
          : false;
        setImpact({ clips: diff.modified.length, cuts: fpsChanged ? moved : 0, error: null });
        highlightClips(diff.modified, 60_000);
      })
      .catch((error: unknown) => {
        if (!cancelled) setImpact({ clips: 0, cuts: 0, error: translateCommandError(error) });
      });
    return () => {
      cancelled = true;
    };
  }, [key]);

  const close = () => {
    highlightClips([], 0);
    compositionDialogStore.set(false);
  };
  const apply = async () => {
    if (change.length === 0) return close();
    if (await run("history.compositionSettings", change)) close();
  };
  const pick = (preset: FormatPreset) => {
    setWidth(preset.width);
    setHeight(preset.height);
  };

  return (
    <Dialog
      onClose={close}
      title={t("composition.title", { name: sequence?.name ?? "" })}
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button
            variant="primary"
            onClick={() => void apply()}
            disabled={change.length === 0 || impact.error != null}
          >
            {t("composition.apply")}
          </Button>
        </>
      }
    >
      <section className="flex flex-col gap-2">
        <h3 className="text-2xs font-medium text-fg-muted">{t("composition.format")}</h3>
        <PresetGrid width={width} height={height} onPick={pick} />
        <div className="flex items-center gap-2 text-sm text-fg-muted">
          <SizeInput label={t("composition.width")} value={width} onChange={setWidth} />
          <span aria-hidden>×</span>
          <SizeInput label={t("composition.height")} value={height} onChange={setHeight} />
          <span className="tabular text-2xs">{ratioLabel(width, height)}</span>
        </div>
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-2xs font-medium text-fg-muted">{t("composition.frameRate")}</h3>
        <FrameRateField value={fps} onChange={setFps} />
      </section>

      {sizeChanged && hasClips && (
        <section className="flex flex-col gap-2">
          <h3 className="text-2xs font-medium text-fg-muted">{t("composition.conform")}</h3>
          <div className="grid grid-cols-3 gap-2">
            {CONFORM_STRATEGIES.map((strategy) => (
              <button
                key={strategy}
                type="button"
                aria-pressed={conform === strategy}
                onClick={() => setConform(strategy)}
                className={`press flex flex-col gap-0.5 rounded-md border p-2 text-left ${
                  conform === strategy
                    ? "border-accent bg-accent-subtle"
                    : "border-border-strong hover:bg-neutral-700"
                }`}
              >
                <span className="text-sm text-fg">{tk(`composition.strategies.${strategy}`)}</span>
                <span className="text-2xs text-fg-muted">
                  {tk(`composition.strategies.${strategy}Hint`)}
                </span>
              </button>
            ))}
          </div>
        </section>
      )}

      <p className="min-h-5 text-sm text-fg-muted" role="status">
        {impact.error ? (
          <span className="text-danger">{impact.error}</span>
        ) : change.length === 0 ? (
          t("composition.noChange")
        ) : (
          [
            t("composition.impactClips", { count: impact.clips }),
            impact.cuts > 0
              ? t("composition.impactCuts", {
                  count: impact.cuts,
                  fps: formatRate(fps, i18n.language),
                })
              : null,
          ]
            .filter(Boolean)
            .join(" · ")
        )}
      </p>
    </Dialog>
  );
}

function SizeInput({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const n = Math.round(Number(text));
    if (Number.isFinite(n) && n >= 16 && n <= 16384) onChange(n - (n % 2));
    else setText(String(value));
  };
  return (
    <input
      aria-label={label}
      inputMode="numeric"
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
      className="tabular h-7 w-20 field px-2 text-fg outline-none"
    />
  );
}

/** Préréglages visuels : un rectangle au bon ratio, le nom et l'usage. */
export function PresetGrid({
  width,
  height,
  onPick,
  automatic,
}: {
  width: number | null;
  height: number | null;
  onPick: (preset: FormatPreset) => void;
  /** Carte « Automatique » en tête (nouveau projet) : sélectionnée quand `width` est `null`. */
  automatic?: { selected: boolean; onPick: () => void };
}) {
  const { t } = useTranslation();
  return (
    <div className="grid grid-cols-3 gap-2">
      {automatic && (
        <PresetCard
          selected={automatic.selected}
          onClick={automatic.onPick}
          title={t("composition.presets.auto")}
          hint={t("composition.presets.autoHint")}
          shape={null}
        />
      )}
      {FORMAT_PRESETS.map((preset) => (
        <PresetCard
          key={preset.id}
          selected={preset.width === width && preset.height === height}
          onClick={() => onPick(preset)}
          title={tk(preset.labelKey)}
          hint={tk(preset.hintKey)}
          shape={{ width: preset.width, height: preset.height }}
        />
      ))}
    </div>
  );
}

function PresetCard({
  selected,
  onClick,
  title,
  hint,
  shape,
}: {
  selected: boolean;
  onClick: () => void;
  title: string;
  hint: string;
  shape: { width: number; height: number } | null;
}) {
  // Rectangle dans une boîte de 28 px : le ratio se voit d'un coup d'œil.
  const scale = shape ? 28 / Math.max(shape.width, shape.height) : 0;
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={`press flex items-center gap-2.5 rounded-md border p-2 text-left ${
        selected ? "border-accent bg-accent-subtle" : "border-border-strong hover:bg-neutral-700"
      }`}
    >
      <span className="flex h-8 w-8 shrink-0 items-center justify-center">
        {shape ? (
          <span
            className={`rounded-[3px] border-2 ${selected ? "border-accent" : "border-fg-muted"}`}
            style={{ width: shape.width * scale, height: shape.height * scale }}
          />
        ) : (
          <span
            className={`h-6 w-6 rounded-[3px] border-2 border-dashed ${selected ? "border-accent" : "border-fg-muted"}`}
          />
        )}
      </span>
      <span className="flex min-w-0 flex-col">
        <span className="truncate text-sm text-fg">{title}</span>
        <span className="truncate text-2xs text-fg-muted">{hint}</span>
      </span>
    </button>
  );
}
