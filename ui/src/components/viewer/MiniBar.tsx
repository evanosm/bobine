import { useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { tk } from "../../i18n";
import { useStoreSelector } from "../../lib/store";
import { agentViewStore } from "../ai/agentView";
import { ActionButton, SpeedMenu } from "../timeline/ContextBar";
import {
  AdjustIcon,
  BladeIcon,
  BobIcon,
  CrosshairIcon,
  type Icon,
  KeyframeIcon,
  LinkSlashIcon,
  SwatchIcon,
  TransitionIcon,
} from "../ui/icons";
import { type MiniItem, miniBarItems } from "./barPlacement";
import type { Rect } from "./transformGesture";

/** Action du registre, icône et libellé court de chaque bouton (Vitesse : le menu de la timeline). */
const BUTTONS: Record<Exclude<MiniItem, "speed">, { id: string; icon: Icon; short: string }> = {
  style: { id: "inspector.style", icon: SwatchIcon, short: "miniBar.style" },
  animate: { id: "inspector.animate", icon: KeyframeIcon, short: "miniBar.animate" },
  ask: { id: "ai.askSelection", icon: BobIcon, short: "miniBar.ask" },
  // Même action et même nom que dans la timeline (« Scinder »).
  cut: { id: "timeline.cut", icon: BladeIcon, short: "contextBar.cut" },
  fade: { id: "inspector.fade", icon: TransitionIcon, short: "miniBar.fade" },
  frame: { id: "inspector.frame", icon: CrosshairIcon, short: "miniBar.frame" },
  effects: { id: "inspector.effects", icon: AdjustIcon, short: "miniBar.effects" },
  ungroup: { id: "group.ungroup", icon: LinkSlashIcon, short: "miniBar.ungroup" },
};

/**
 * Mini-barre flottante de la sélection (Scène, 0.6.1) : trois actions du registre au plus,
 * au-dessus du calque choisi (`miniBarPlace`), « Demander » (Bob) après un séparateur. Le
 * viewer la retire pendant un geste et pendant la lecture ; elle revient en fondu.
 */
export function MiniBar({
  clip,
  still,
  place,
  onSize,
}: {
  clip: Clip;
  /** Image fixe : pas de vitesse. */
  still: boolean;
  place: Rect;
  /** Taille mesurée de la barre (la place et la poignée de rotation en dépendent). */
  onSize: (size: { width: number; height: number }) => void;
}) {
  const { t } = useTranslation();
  const bob = useStoreSelector(agentViewStore, (view) => view.access !== "none");
  const items = miniBarItems(clip, still, bob);
  const bar = useRef<HTMLDivElement>(null);
  const report = useRef(onSize);
  report.current = onSize;

  useLayoutEffect(() => {
    const element = bar.current;
    if (!element) return;
    const measure = () =>
      report.current({ width: element.offsetWidth, height: element.offsetHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  return (
    <div
      ref={bar}
      role="toolbar"
      aria-label={t("miniBar.title")}
      // Les clics de la barre ne sont pas des gestes du viewer (sélection, déplacement).
      onPointerDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      className="float-in absolute flex h-[38px] items-center gap-0.5 rounded-lg bg-overlay px-[3px] shadow-[var(--shadow-float)]"
      style={{ left: place.x, top: place.y }}
    >
      {items.map((item) =>
        item === "speed" ? (
          <SpeedMenu key="speed" clips={[clip]} />
        ) : (
          <span key={item} className="flex items-center gap-0.5">
            {item === "ask" && <span aria-hidden className="mx-0.5 h-[18px] w-px bg-border" />}
            <ActionButton
              id={BUTTONS[item].id}
              icon={BUTTONS[item].icon}
              short={tk(BUTTONS[item].short)}
              ai={item === "ask"}
            />
          </span>
        ),
      )}
    </div>
  );
}
