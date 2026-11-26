import { useId } from "react";
import { useTranslation } from "react-i18next";
import type { ScaleMode } from "../../bindings";
import { tk } from "../../i18n";
import { Segmented } from "../ui/Segmented";
import { type FramingEffect, framingEffect, framingRects } from "./exportPlan";
import { useSmoothed } from "./useSmoothed";

const BOX_W = 96;
const BOX_H = 56;

/**
 * Petit schéma du cadrage : le cadre exporté (trait plein) et l'image de la séquence posée dedans.
 * Ce qui dépasse du cadre est estompé (c'est ce qui sera coupé), les bandes restent vides.
 */
function FramingDiagram({
  sequenceRatio,
  outputRatio,
  mode,
}: {
  sequenceRatio: number;
  outputRatio: number;
  mode: ScaleMode;
}) {
  const clip = useId();
  const target = framingRects(sequenceRatio, outputRatio, mode);
  // Le schéma se transforme d'un cadrage à l'autre au lieu de sauter.
  const [frameW = 1, ix = 0, iy = 0, iw = 1, ih = 1] = useSmoothed([
    target.frameW,
    target.image.x,
    target.image.y,
    target.image.w,
    target.image.h,
  ]);
  const frameH = 1;
  const image = { x: ix, y: iy, w: iw, h: ih };
  const extentW = Math.max(frameW, image.w);
  const extentH = Math.max(frameH, image.h);
  const k = Math.min(BOX_W / extentW, BOX_H / extentH) * 0.92;
  const ox = (BOX_W - extentW * k) / 2 - Math.min(0, image.x) * k;
  const oy = (BOX_H - extentH * k) / 2 - Math.min(0, image.y) * k;
  const rect = (x: number, y: number, w: number, h: number) => ({
    x: ox + x * k,
    y: oy + y * k,
    width: w * k,
    height: h * k,
  });
  const frame = rect(0, 0, frameW, frameH);
  const picture = rect(image.x, image.y, image.w, image.h);
  return (
    <svg
      aria-hidden
      width={BOX_W}
      height={BOX_H}
      viewBox={`0 0 ${BOX_W} ${BOX_H}`}
      className="shrink-0"
    >
      <clipPath id={clip}>
        <rect {...frame} />
      </clipPath>
      <rect {...frame} className="fill-field" />
      <rect {...picture} className="fill-accent-subtle" opacity={0.45} />
      <rect {...picture} className="fill-accent-subtle" clipPath={`url(#${clip})`} />
      <rect {...frame} rx={2} className="fill-none stroke-accent" strokeWidth={1.5} />
    </svg>
  );
}

/**
 * Cadrage de l'export (audit du 2026-11-24, P0-2) : quand le format exporté n'a pas le rapport de
 * la séquence, on dit ce qui arrive à l'image, on le dessine et on laisse choisir. Jamais caché.
 */
export function ExportFraming({
  sequenceRatio,
  outputRatio,
  mode,
  onChange,
}: {
  sequenceRatio: number;
  outputRatio: number;
  mode: ScaleMode;
  onChange: (mode: ScaleMode) => void;
}) {
  const { t } = useTranslation();
  const effect: FramingEffect = framingEffect(sequenceRatio, outputRatio, mode);
  return (
    <div className="flex items-center gap-4">
      <FramingDiagram sequenceRatio={sequenceRatio} outputRatio={outputRatio} mode={mode} />
      <div className="flex min-w-0 flex-col gap-1.5">
        <p className="text-sm text-fg">{tk(`export.framing.${effect}`)}</p>
        <Segmented<ScaleMode>
          label={t("export.scale.title")}
          value={mode}
          onChange={onChange}
          options={[
            { value: "fill", label: t("export.scale.fill") },
            { value: "fit", label: t("export.scale.fit") },
            { value: "stretch", label: t("export.scale.stretch") },
          ]}
        />
      </div>
    </div>
  );
}
