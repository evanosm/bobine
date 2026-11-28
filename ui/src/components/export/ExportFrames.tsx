import { type RefObject, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Tooltip } from "../ui/Tooltip";
import { frameRect, type Size, viewerViewStore } from "../viewer/viewerView";
import { type Corner, type FormatFrame, formatFrames } from "./exportFormats";
import { chooseExportPreset, exportSessionStore, refusedPresets } from "./exportSession";
import { presetLabel } from "./exportShared";

const PILL_POSITION: Record<Corner, string> = {
  "top-left": "top-3 left-3",
  "top-right": "top-3 right-3",
  "bottom-left": "bottom-3 left-3",
  "bottom-right": "bottom-3 right-3",
};

function useHoleSize(hole: RefObject<HTMLDivElement | null>): Size {
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  useEffect(() => {
    const element = hole.current;
    if (!element) return;
    const observer = new ResizeObserver(() =>
      setSize({ width: element.clientWidth, height: element.clientHeight }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [hole]);
  return size;
}

/**
 * Cadres des formats d'export sur l'image (0.6.1, « export sur la scène ») : le format choisi en
 * trait plein accent avec sa pastille pleine, les autres en tirets blancs. Un clic sur un cadre
 * choisit son format. Un format refusé (vertical depuis un projet horizontal) reste dessiné,
 * grisé, avec quoi faire en infobulle. Posé dans le trou du viewer, au rectangle de `frameRect`
 * (même source que wgpu), à la place de l'overlay d'édition.
 */
export function ExportFrames({
  hole,
  canvas,
}: {
  hole: RefObject<HTMLDivElement | null>;
  canvas: Size;
}) {
  const session = useStore(exportSessionStore);
  const view = useStore(viewerViewStore);
  const size = useHoleSize(hole);
  if (size.width === 0 || !session.base) return null;
  const image = frameRect({ x: 0, y: 0, ...size }, canvas, view, window.devicePixelRatio);
  const frames = formatFrames(
    session.presets,
    canvas,
    { id: session.base.id, mode: session.settings?.video?.scale_mode ?? "fill" },
    refusedPresets(session),
  );
  return (
    <div className="pointer-events-none absolute inset-0">
      {frames.map((frame) => (
        <FrameBox
          key={frame.label}
          frame={frame}
          style={{
            left: image.x + frame.rect.x * image.width,
            top: image.y + frame.rect.y * image.height,
            width: frame.rect.w * image.width,
            height: frame.rect.h * image.height,
          }}
        />
      ))}
    </div>
  );
}

function FrameBox({
  frame,
  style,
}: {
  frame: FormatFrame;
  style: { left: number; top: number; width: number; height: number };
}) {
  const { t } = useTranslation();
  const preset = useStore(exportSessionStore).presets.find((p) => p.id === frame.presetId);
  const name = preset ? presetLabel(preset) : "";
  // Le cadre qui couvre toute l'image en suit l'arrondi ; les cadres intérieurs, 12 px.
  const full = frame.rect.x <= 0.001 && frame.rect.y <= 0.001 && frame.rect.w >= 0.999;
  const radius = full ? "rounded-xl" : "rounded-lg";
  const border = frame.selected
    ? "border-2 border-accent"
    : "border-2 border-dashed border-viewer-chip-fg/75 hover:border-viewer-chip-fg";
  const box = (
    <button
      type="button"
      aria-pressed={frame.selected}
      aria-disabled={frame.refused || undefined}
      aria-label={
        frame.refused
          ? `${frame.label} · ${t("export.frames.refused")}`
          : `${frame.label} · ${name}`
      }
      onClick={() => {
        if (!frame.refused && preset && !frame.selected) chooseExportPreset(preset);
      }}
      className={`pointer-events-auto absolute ${radius} ${border} transition-colors duration-(--dur-fast) ease-(--ease-out) ${
        frame.refused ? "cursor-not-allowed opacity-35" : ""
      }`}
      style={style}
    >
      <span
        className={`tabular absolute ${PILL_POSITION[frame.corner]} flex h-7 items-center rounded-full px-3 text-2xs font-medium whitespace-nowrap ${
          frame.selected ? "bg-accent-solid text-accent-fg" : "bg-viewer-chip text-viewer-chip-fg"
        }`}
      >
        {frame.selected ? `${frame.label} · ${name}` : frame.label}
      </span>
    </button>
  );
  if (frame.refused) {
    return (
      <Tooltip label={t("export.frames.refused")} side="top">
        {box}
      </Tooltip>
    );
  }
  return frame.selected ? box : <Tooltip label={name}>{box}</Tooltip>;
}
