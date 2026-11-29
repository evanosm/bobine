import { useTranslation } from "react-i18next";
import { runAction } from "../../actions/registry";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { SHAPE_TOOLS, type ViewerTool, viewerToolStore } from "../../project/maskTools";
import {
  type Icon,
  MaskEllipseIcon,
  MaskPolygonIcon,
  MaskRectIcon,
  MaskStarIcon,
  PenIcon,
  SelectArrowIcon,
} from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
import { penStore } from "./pen";

const ICONS: Record<ViewerTool | "pen", Icon> = {
  select: SelectArrowIcon,
  rectangle: MaskRectIcon,
  ellipse: MaskEllipseIcon,
  polygon: MaskPolygonIcon,
  star: MaskStarIcon,
  pen: PenIcon,
};

/** Aide de chaque outil (infobulle) : gestes et modificateurs. */
const HINTS: Partial<Record<ViewerTool | "pen", string>> = {
  rectangle: "viewer.tools.shapeHint",
  ellipse: "viewer.tools.shapeHint",
  polygon: "viewer.tools.centerHint",
  star: "viewer.tools.centerHint",
  pen: "viewer.tools.penHint",
};

/**
 * Barre d'outils de dessin du viewer (masques à la After Effects) : sélection, rectangle, ellipse,
 * polygone, étoile, plume. Chaque bouton lance une action du registre (`tool.*`), comme son
 * raccourci. Posée sur la toile dans la rangée du transport, avec son propre fond.
 */
export function DrawToolbar() {
  const { t } = useTranslation();
  const tool = useStore(viewerToolStore);
  const pen = useStore(penStore);
  const items: (ViewerTool | "pen")[] = ["select", ...SHAPE_TOOLS, "pen"];
  return (
    <div
      role="toolbar"
      aria-label={t("viewer.tools.title")}
      className="pointer-events-auto flex items-center gap-0.5 rounded-xl bg-overlay p-1 shadow-[var(--shadow-float)]"
    >
      {items.map((item) => {
        const Glyph = ICONS[item];
        const active = item === "pen" ? pen !== null : pen === null && tool === item;
        const name = tk(`viewer.tools.${item}`);
        const hint = HINTS[item];
        return (
          <Tooltip
            key={item}
            side="top"
            actionId={`tool.${item}`}
            label={
              hint ? (
                <span className="flex flex-col gap-0.5">
                  <span>{name}</span>
                  <span className="font-normal text-fg-muted">{tk(hint)}</span>
                </span>
              ) : (
                name
              )
            }
          >
            <button
              type="button"
              aria-label={name}
              aria-pressed={active}
              onClick={() => runAction(`tool.${item}`)}
              className={`inline-flex size-field shrink-0 items-center justify-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover active:bg-pressed ${
                active ? "bg-pressed text-accent" : "text-fg-muted hover:text-fg"
              }`}
            >
              <Glyph size={16} aria-hidden />
            </button>
          </Tooltip>
        );
      })}
    </div>
  );
}
