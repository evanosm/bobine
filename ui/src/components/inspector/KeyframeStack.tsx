import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { formatNumber } from "../../lib/format";
import { isCamera } from "../../project/camera";
import { rateLabel } from "../../project/clipTiming";
import { PropDisclosure } from "../ui/PropDisclosure";
import { MotionDetail } from "./AnimationDetail";
import type { AppliedRow } from "./appliedRows";
import { BlockTitle } from "./FrameBlock";
import type { Selected } from "./PropField";

/**
 * Keyframes posées à la main (Scène) : une ligne `.prop` par propriété animée (« Taille ·
 * 3 points »), le chevron déplie sa courbe. Entrée, sortie, fondu et vitesse ont leurs lignes
 * fixes (`MotionSection`). Rien d'animé : rien du tout. Lignes : `appliedRows` (pur, testé).
 */
export function KeyframeStack({
  rows,
  selected,
  open,
  onToggle,
}: {
  rows: AppliedRow[];
  selected: Selected[];
  open: ReadonlySet<string>;
  onToggle: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const motions = rows.filter((r) => r.kind === "motion");
  if (motions.length === 0) return null;
  return (
    <section data-section="inspector.applied" className="flex flex-col pb-4">
      <BlockTitle>{t("inspector.stack.keyframes")}</BlockTitle>
      {motions.map((row) => {
        if (row.kind !== "motion") return null;
        // Le `scale` d'une caméra est son zoom : la ligne le dit (comme le Cadre de la caméra).
        const camera = selected.some((s) => row.clips.includes(s.clip.id) && isCamera(s.clip));
        const { title, summary } = describeRow(
          row,
          (key, values) => tk(key, values),
          i18n.language,
          camera,
        );
        const clips = selected.filter((s) => row.clips.includes(s.clip.id)).map((s) => s.clip);
        return (
          <PropDisclosure
            key={row.id}
            rowId={row.id}
            label={title}
            value={summary}
            open={open.has(row.id)}
            onToggle={() => onToggle(row.id)}
          >
            <MotionDetail clips={clips} prop={row.prop} />
          </PropDisclosure>
        );
      })}
    </section>
  );
}

type Translate = (key: string, values?: Record<string, string | number>) => string;

/** Nom et résumé court d'une ligne (« Vitesse · 2× », « Taille · 2 points »). */
export function describeRow(
  row: AppliedRow,
  t: Translate,
  locale: string,
  camera = false,
): { title: string; summary: string } {
  const seconds = (s: number) =>
    t("inspector.stack.seconds", { value: formatNumber(s, 1, locale) });
  if (row.pending)
    return { title: t(`inspector.stack.kinds.${row.kind}`), summary: t("inspector.stack.pending") };
  switch (row.kind) {
    case "entry":
    case "exit":
      return { title: t(`inspector.stack.kinds.${row.kind}`), summary: seconds(row.seconds) };
    case "motion":
      return {
        title:
          camera && row.prop === "scale"
            ? t("inspector.camera.zoom")
            : t(`inspector.stack.props.${row.prop}`),
        summary: t("inspector.stack.points", { count: row.points }),
      };
    case "fade": {
      const parts = [
        row.fadeIn > 0 ? t("inspector.stack.fadeIn", { value: seconds(row.fadeIn) }) : "",
        row.fadeOut > 0 ? t("inspector.stack.fadeOut", { value: seconds(row.fadeOut) }) : "",
      ].filter(Boolean);
      return { title: t("inspector.stack.kinds.fade"), summary: parts.join(", ") };
    }
    case "speed":
      return { title: t("inspector.stack.kinds.speed"), summary: rateLabel(row.rate, locale) };
  }
}
