import { AnimatePresence, m } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { DUR, EASE_OUT } from "../../styles/motion";
import { CheckIcon, ReelIcon } from "../ui/icons";
import { celebrationStore } from "./exportStore";

/** Durée totale du moment, sous la limite de 1,2 s de knowledge/12. */
export const CELEBRATION_MS = 1100;

/**
 * Moment de plaisir n° 1 (V0) : export terminé → la bobine tourne, puis une coche. Moins de
 * 1,2 s, au premier export de la session seulement, désactivable (menu Fichier). Ne bloque
 * rien (aucun clic intercepté). Avec `prefers-reduced-motion`, `MotionConfig` ne garde que le
 * fondu d'opacité.
 */
export function ExportCelebration() {
  const { t } = useTranslation();
  const name = useStore(celebrationStore);

  useEffect(() => {
    if (!name) return;
    const timer = setTimeout(() => celebrationStore.set(null), CELEBRATION_MS);
    return () => clearTimeout(timer);
  }, [name]);

  return (
    <AnimatePresence>
      {name && (
        <m.div
          key={name}
          role="status"
          aria-label={t("export.celebration", { name })}
          initial={{ opacity: 0, scale: 0.96 }}
          animate={{ opacity: 1, scale: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: DUR.base, ease: EASE_OUT }}
          // Petit billet de pellicule sombre (DA du site) : la bobine tourne, puis la coche.
          className="film-ticket film-dark pointer-events-none fixed top-1/3 left-1/2 z-50 -ml-12 flex h-24 w-24 items-center justify-center"
        >
          <span aria-hidden className="film-perf" />
          <m.span
            className="absolute text-accent"
            initial={{ rotate: 0, opacity: 1 }}
            animate={{ rotate: 360, opacity: 0 }}
            transition={{
              rotate: { duration: 0.6, ease: EASE_OUT },
              opacity: { delay: 0.55, duration: 0.15 },
            }}
          >
            <ReelIcon size={40} aria-hidden />
          </m.span>
          <m.span
            className="absolute text-ok"
            initial={{ opacity: 0, scale: 0.6 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ delay: 0.6, duration: 0.25, ease: EASE_OUT }}
          >
            <CheckIcon size={40} aria-hidden />
          </m.span>
        </m.div>
      )}
    </AnimatePresence>
  );
}
