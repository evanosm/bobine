import { useTranslation } from "react-i18next";
import type { Clip, FadeCurve, Sequence, Track } from "../../bindings";
import { tk } from "../../i18n";
import { formatNumber } from "../../lib/format";
import { fadeCurvesFor, fadeSeconds } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import {
  FADE_PRESETS,
  type FadePresetId,
  fadePresetCommands,
  fadePresetOf,
} from "../../project/fadePresets";
import { setFade } from "../../project/retouch";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Tiles } from "../ui/Tiles";
import { Toggle } from "../ui/Toggle";

/**
 * Fondus (V4), seul endroit où on les règle en détail : section Animation pour l'image, section
 * Son pour l'audio. La timeline n'a que les poignées, la barre contextuelle ouvre ces champs.
 */

const SELECT = "h-field w-full field px-2 text-sm";

/** Durées des fondus d'entrée et de sortie (essentiels). */
export function FadeFields({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const first = clips[0];
  if (!first) return null;
  const { fadeIn, fadeOut } = fadeSeconds(first);
  const same = (edge: "in" | "out") =>
    clips.every(
      (c) =>
        fadeSeconds(c)[edge === "in" ? "fadeIn" : "fadeOut"] === (edge === "in" ? fadeIn : fadeOut),
    );
  const ids = clips.map((c) => c.id);
  return (
    <>
      <NumberField
        label={t("fades.in")}
        value={same("in") ? fadeIn : null}
        unit="s"
        step={0.1}
        precision={2}
        min={0}
        defaultValue={0}
        onCommit={(v) => void setFade(ids, "in", v)}
      />
      <NumberField
        label={t("fades.out")}
        value={same("out") ? fadeOut : null}
        unit="s"
        step={0.1}
        precision={2}
        min={0}
        defaultValue={0}
        onCommit={(v) => void setFade(ids, "out", v)}
      />
    </>
  );
}

/** Formes des fondus (Avancé), selon la piste : audio puissance constante, vidéo S. */
export function FadeCurveFields({ clips, kind }: { clips: Clip[]; kind: Track["kind"] }) {
  const { t } = useTranslation();
  const first = clips[0];
  if (!first) return null;
  const curves = fadeCurvesFor(kind);
  const ids = clips.map((c) => c.id);
  const field = (edge: "in" | "out") => {
    const fade = edge === "in" ? first.props.fade_in : first.props.fade_out;
    const seconds = fadeSeconds(first)[edge === "in" ? "fadeIn" : "fadeOut"];
    return (
      <Row
        label={edge === "in" ? t("fades.shapeIn") : t("fades.shapeOut")}
        labelWidth="md"
        className="h-row pl-1"
        contentClassName="flex items-center gap-1"
      >
        <select
          aria-label={edge === "in" ? t("fades.shapeIn") : t("fades.shapeOut")}
          className={SELECT}
          disabled={!fade}
          value={fade?.curve ?? curves[0]}
          onChange={(e) => void setFade(ids, edge, seconds, e.target.value as FadeCurve)}
        >
          {curves.map((curve) => (
            <option key={curve} value={curve}>
              {tk(`fades.curves.${curve}`)}
            </option>
          ))}
        </select>
      </Row>
    );
  };
  return (
    <>
      {field("in")}
      {field("out")}
    </>
  );
}

/** Micro-fondus anti-clic de 3 ms : un réglage de la séquence, rangé dans Son, Avancé. */
export function MicroFadesToggle({ sequence }: { sequence: Sequence }) {
  const { t } = useTranslation();
  return (
    <Toggle
      label={t("fades.microFades")}
      checked={sequence.micro_fades ?? true}
      onChange={(on) =>
        void run(on ? "history.microFadesOn" : "history.microFadesOff", [
          {
            type: "SetSequenceSettings",
            width: null,
            height: null,
            fps: null,
            auto_settings: null,
            conform: null,
            micro_fades: on,
          },
        ])
      }
    />
  );
}

/**
 * Fondus en vignettes (Scène, règle 6) : aucun, court, moyen, long, aux deux bords en une
 * transaction. L'enveloppe de chaque vignette montre la durée relative de ses rampes.
 */
export function FadeTiles({ clips, sequence }: { clips: Clip[]; sequence: Sequence }) {
  const { t, i18n } = useTranslation();
  const active = fadePresetOf(clips, sequence.fps);
  const pick = (id: FadePresetId) => {
    const preset = FADE_PRESETS.find((p) => p.id === id);
    if (!preset) return;
    void run("history.setFades", fadePresetCommands(clips, preset.seconds, sequence.fps));
  };
  return (
    <Tiles
      label={t("fades.presets.label")}
      active={active}
      onPick={pick}
      items={FADE_PRESETS.map((preset) => ({
        id: preset.id,
        label: tk(`fades.presets.${preset.id}`),
        content: (
          <>
            <FadeEnvelope ramp={preset.seconds} />
            <span className="font-mono text-2xs text-fg-muted">
              {preset.seconds === 0
                ? "0"
                : t("inspector.stack.seconds", {
                    value: formatNumber(preset.seconds, 2, i18n.language),
                  })}
            </span>
          </>
        ),
      }))}
    />
  );
}

/** Enveloppe d'un fondu : montée, palier, descente ; `ramp` en secondes (1 s = un tiers). */
function FadeEnvelope({ ramp }: { ramp: number }) {
  const r = Math.min(1, ramp) * 12;
  return (
    <svg viewBox="0 0 40 16" aria-hidden className="h-4 w-10 text-fg-muted">
      <path
        d={`M2 14 L${2 + r} 3 L${38 - r} 3 L38 14`}
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
    </svg>
  );
}
