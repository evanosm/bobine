import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { blurFill } from "../../project/blurFill";
import { type PipCorner, placePip, setCrop } from "../../project/retouch";
import { Button } from "../ui/Button";
import { NumberField } from "../ui/NumberField";
import { cropModeStore } from "../viewer/ViewerOverlay";

const CORNERS: PipCorner[] = ["top_left", "top_right", "bottom_left", "bottom_right", "full"];

/**
 * Recadrage et incrustation (V4), dans « Plus » sous le cadre : coins rapides, recadrage dans le viewer
 * ou au pourcentage, coins arrondis compris. Clips de pistes vidéo.
 */
export function CropFields({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const cropMode = useStore(cropModeStore);
  const first = clips[0];
  if (!first) return null;
  const ids = clips.map((c) => c.id);
  const crop = first.props.crop ?? { left: 0, top: 0, right: 0, bottom: 0, radius: 0 };
  const side = (key: "left" | "top" | "right" | "bottom" | "radius", label: string) => (
    <NumberField
      label={label}
      value={Math.round((crop[key] ?? 0) * 1000) / 10}
      unit="%"
      min={0}
      max={key === "radius" ? 100 : 98}
      step={1}
      precision={1}
      defaultValue={0}
      onCommit={(v) => setCrop(ids, { [key]: Math.min(1, Math.max(0, v / 100)) })}
    />
  );
  return (
    <>
      <h4 className="pt-2 pb-0.5 text-2xs font-semibold text-fg-muted">
        {t("inspector.sections.crop")}
      </h4>
      <h4 className="pl-1 text-2xs font-semibold text-fg-muted">{t("frame.pip")}</h4>
      <div className="grid grid-cols-5 gap-1 pb-1 pl-1">
        {CORNERS.map((corner) => (
          <button
            key={corner}
            type="button"
            title={tk(`frame.corners.${corner}`)}
            aria-label={tk(`frame.corners.${corner}`)}
            onClick={() => placePip(ids, corner)}
            className="relative h-8 rounded-sm border border-border bg-surface-raised hover:border-border-strong"
          >
            <span
              className={`absolute rounded-[2px] bg-accent ${
                corner === "full"
                  ? "inset-1"
                  : `h-2.5 w-4 ${corner.startsWith("top") ? "top-1" : "bottom-1"} ${
                      corner.endsWith("left") ? "left-1" : "right-1"
                    }`
              }`}
            />
          </button>
        ))}
      </div>
      <div className="flex gap-1 pb-1 pl-1">
        <Button variant="secondary" onClick={() => blurFill(ids)}>
          {t("frame.blurFill")}
        </Button>
        <Button
          aria-pressed={cropMode}
          variant={cropMode ? "primary" : "secondary"}
          onClick={() => cropModeStore.set(!cropMode)}
        >
          {t("frame.cropInViewer")}
        </Button>
      </div>
      {side("left", t("frame.left"))}
      {side("right", t("frame.right"))}
      {side("top", t("frame.top"))}
      {side("bottom", t("frame.bottom"))}
      {side("radius", t("frame.radius"))}
    </>
  );
}
