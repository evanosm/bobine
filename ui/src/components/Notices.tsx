import { AnimatePresence, m } from "motion/react";
import type { FocusEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { dismiss, noticesStore, pauseNotice, resumeNotice } from "../lib/notifications";
import { useStore } from "../lib/store";
import { DUR, EASE_OUT } from "../styles/motion";
import { AlertIcon, CheckCircleIcon, CloseIcon, InfoIcon } from "./ui/icons";
import { updateNoticeShown, updateStore } from "./updates/updates";

/**
 * Messages éphémères centrés en bas, ou à droite quand la notification de mise à jour occupe
 * le bas à gauche. Une erreur porte TOUJOURS une icône (triangle) en plus de sa couleur : rouge
 * = marque = danger, la couleur seule ne porte jamais de sens. Un message survolé ou focalisé
 * ne disparaît pas (`pauseNotice`) ; une erreur est annoncée tout de suite (`role=alert`).
 */
export function Notices() {
  const { t } = useTranslation();
  const notices = useStore(noticesStore);
  const aside = updateNoticeShown(useStore(updateStore));
  // Le minuteur ne repart que quand ni la souris ni le focus ne sont plus sur le message.
  const pointerLeave = (id: string) => (e: PointerEvent<HTMLDivElement>) => {
    if (!e.currentTarget.contains(document.activeElement)) resumeNotice(id);
  };
  const blur = (id: string) => (e: FocusEvent<HTMLDivElement>) => {
    const next = e.relatedTarget;
    if (next instanceof Node && e.currentTarget.contains(next)) return;
    if (!e.currentTarget.matches(":hover")) resumeNotice(id);
  };
  return (
    <div
      role="status"
      aria-live="polite"
      className={`pointer-events-none fixed bottom-5 z-50 flex w-[26rem] max-w-[calc(100vw-2rem)] flex-col items-center gap-3 ${
        aside ? "right-5" : "left-1/2 -translate-x-1/2"
      }`}
    >
      <AnimatePresence initial={false}>
        {notices.map((notice) => {
          const Icon =
            notice.kind === "error" ? AlertIcon : notice.kind === "ok" ? CheckCircleIcon : InfoIcon;
          return (
            <m.div
              key={notice.id}
              role={notice.kind === "error" ? "alert" : undefined}
              exit={{ opacity: 0 }}
              transition={{ duration: DUR.fast, ease: EASE_OUT }}
              onPointerEnter={() => pauseNotice(notice.id)}
              onPointerLeave={pointerLeave(notice.id)}
              onFocus={() => pauseNotice(notice.id)}
              onBlur={blur(notice.id)}
              data-kind={notice.kind}
              className="float-in notice film-dark pointer-events-auto flex w-full items-start gap-3 text-sm"
            >
              <span className="film-perf" aria-hidden />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <span className="notice-kind edge-num flex items-center gap-1.5">
                  <Icon size={11} aria-hidden />
                  {t(`notice.${notice.kind}`)}
                </span>
                <p className="text-fg">
                  {notice.text}
                  {[notice.action, notice.more].map(
                    (action) =>
                      action && (
                        <span key={action.label}>
                          {" · "}
                          <button
                            type="button"
                            className="font-medium text-accent hover:text-accent-hover"
                            onClick={() => {
                              action.run();
                              dismiss(notice.id);
                            }}
                          >
                            {action.label}
                          </button>
                        </span>
                      ),
                  )}
                </p>
              </div>
              <button
                type="button"
                aria-label={t("dialogs.close")}
                className="-mt-0.5 rounded-sm p-1 text-fg-muted hover:bg-hover hover:text-fg"
                onClick={() => dismiss(notice.id)}
              >
                <CloseIcon size={14} aria-hidden />
              </button>
            </m.div>
          );
        })}
      </AnimatePresence>
    </div>
  );
}
