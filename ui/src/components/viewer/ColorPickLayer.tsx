import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { colorPickStore, pickColorAt } from "../../project/colorPick";

/**
 * Pipette armée (2026-11-29) : une couche sur toute l'image prend le clic suivant, lit la couleur
 * à cet endroit du cadre et la pose sur l'option visée. Échap ou un clic hors du cadre l'annule.
 */
export function ColorPickLayer({
  cadre,
}: {
  cadre: { x: number; y: number; width: number; height: number };
}) {
  const { t } = useTranslation();
  const pick = useStore(colorPickStore);
  useEffect(() => {
    if (!pick) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      colorPickStore.set(null);
    };
    // Capture : Échap ne doit pas aussi désélectionner ou fermer un tiroir.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [pick]);
  if (!pick) return null;
  return (
    <div
      role="presentation"
      aria-label={t("effects.pickHint")}
      title={t("effects.pickHint")}
      className="absolute inset-0 z-20 cursor-crosshair"
      onPointerDown={(e) => {
        e.preventDefault();
        e.stopPropagation();
        const box = e.currentTarget.getBoundingClientRect();
        const nx = (e.clientX - box.left - cadre.x) / cadre.width;
        const ny = (e.clientY - box.top - cadre.y) / cadre.height;
        colorPickStore.set(null);
        void pickColorAt(pick, nx, ny);
      }}
    />
  );
}
