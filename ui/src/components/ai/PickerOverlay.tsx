import { type PointerEvent, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { setAgentCollapsed } from "../../layout/store";
import { useStore } from "../../lib/store";
import { projectStore } from "../../project/useProject";
import { useModalLayer } from "../ui/useModalLayer";
import { addChip, chipOf, describeRef } from "./context";
import { chipHighlightStore, type PickHit, pickAt, pickerStore, stopPicker } from "./pick/picker";

/** Contour au dégradé IA et étiquette (« Clip · interview.mp4 · 0:12 → 1:04 »). */
function Outline({ hit }: { hit: PickHit }) {
  const label = describeRef(hit.ref, projectStore.get().project);
  const above = hit.rect.y > 24;
  return (
    <>
      <div
        className="ai-outline pointer-events-none fixed"
        style={{
          left: hit.rect.x - 2,
          top: hit.rect.y - 2,
          width: hit.rect.width + 4,
          height: hit.rect.height + 4,
        }}
      />
      <span
        className="ai-gradient pointer-events-none fixed max-w-80 truncate rounded-sm px-1.5 py-0.5 text-2xs font-medium text-white shadow-[var(--shadow-float)]"
        style={{
          left: Math.max(4, hit.rect.x),
          top: above ? hit.rect.y - 22 : hit.rect.y + hit.rect.height + 4,
        }}
      >
        {label}
      </span>
    </>
  );
}

/**
 * Mode sélection (V2, façon inspecteur des DevTools) : une couche transparente au-dessus de
 * toute l'app capte le pointeur (rien n'est modifié en dessous). Survol : contour et étiquette.
 * Clic : ajoute la puce et quitte le mode ; Maj+clic : en ajoute plusieurs sans quitter ;
 * glisser sur la règle : une plage de temps ; Échap : quitte.
 *
 * Hors du mode, la couche montre seulement le contour d'une puce survolée.
 */
export function PickerOverlay() {
  const { t } = useTranslation();
  const picker = useStore(pickerStore);
  const chipHover = useStore(chipHighlightStore);
  const { layer, trapTab } = useModalLayer<HTMLDivElement>(picker.active);
  const drag = useRef<number | null>(null);

  useEffect(() => {
    if (!picker.active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        stopPicker();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [picker.active]);

  if (!picker.active) return chipHover ? <Outline hit={chipHover} /> : null;

  const hover = (e: PointerEvent<HTMLDivElement>) => {
    const hit = pickAt(e.clientX, e.clientY, drag.current ?? undefined, layer.current);
    pickerStore.set((s) => ({ ...s, hover: hit }));
  };

  return (
    <div
      ref={layer}
      role="dialog"
      aria-modal="true"
      aria-label={t("picker.hint")}
      tabIndex={-1}
      onKeyDown={trapTab}
      className="fixed inset-0 z-[70] cursor-crosshair"
      onPointerMove={hover}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        drag.current = e.clientX;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerUp={(e) => {
        const hit = pickAt(e.clientX, e.clientY, drag.current ?? undefined, layer.current);
        drag.current = null;
        if (!hit) return;
        addChip(chipOf(hit.ref, projectStore.get().project));
        setAgentCollapsed(false);
        if (!e.shiftKey) stopPicker();
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        stopPicker();
      }}
    >
      {picker.hover && <Outline hit={picker.hover} />}
      <div className="ai-gradient pointer-events-none fixed top-12 left-1/2 -translate-x-1/2 rounded-md px-3 py-1 text-sm text-white shadow-[var(--shadow-float)]">
        {t("picker.hint")}
      </div>
    </div>
  );
}
