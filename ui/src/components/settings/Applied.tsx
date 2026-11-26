import { AnimatePresence, m, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { DUR, EASE_OUT } from "../../styles/motion";
import { CheckIcon } from "../ui/icons";

/**
 * Retour « réglage appliqué » : `flash()` affiche une coche et « Appliqué » pendant 1,4 s, à la
 * place même du réglage touché. Une nouvelle valeur relance le délai (interruptible).
 */
export function useApplied(): [boolean, () => void] {
  const [shown, setShown] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const flash = () => {
    setShown(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setShown(false), 1400);
  };
  return [shown, flash];
}

/** La coche de confirmation : opacité et petit glissement seulement, fondu sans mouvement réduit. */
export function Applied({ shown }: { shown: boolean }) {
  const { t } = useTranslation();
  const reduced = useReducedMotion() ?? false;
  const away = reduced ? { opacity: 0 } : { opacity: 0, x: -4 };
  return (
    <span className="flex h-4 w-16 shrink-0 items-center" aria-live="polite">
      <AnimatePresence initial={false}>
        {shown && (
          <m.span
            key="applied"
            initial={away}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: DUR.fast, ease: EASE_OUT }}
            className="flex items-center gap-1 text-2xs text-ok"
          >
            <CheckIcon size={12} aria-hidden />
            {t("settings.applied")}
          </m.span>
        )}
      </AnimatePresence>
    </span>
  );
}
