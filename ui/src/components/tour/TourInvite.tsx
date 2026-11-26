import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { SparklesIcon } from "../ui/icons";
import { markTourSeen } from "./onboarding";
import { startTour, tourInviteStore } from "./tour";

/**
 * Invite discrète à la découverte, posée au premier clip d'un projet quand elle n'a jamais été
 * vue ou refusée (audit P0-1). Non bloquante, en bas à gauche : « Essayer » la lance, « Plus
 * tard » la ferme pour cette session, « Ne plus proposer » la range pour de bon (le menu Aide
 * la garde).
 */
export function TourInvite() {
  const { t } = useTranslation();
  const shown = useStore(tourInviteStore);
  if (!shown) return null;
  return (
    <section
      aria-label={t("tour.invite.title")}
      className="film-ticket film-dark float-in fixed bottom-3 left-3 z-50 flex w-80 flex-col gap-2 px-3 pt-5 pb-3 text-sm"
    >
      <span aria-hidden className="film-perf" />
      <div className="flex items-start gap-2">
        <SparklesIcon size={16} className="mt-0.5 shrink-0 text-accent" aria-hidden />
        <div className="flex flex-col gap-0.5">
          <span className="font-medium text-fg">{t("tour.invite.title")}</span>
          <span className="text-2xs text-fg-muted">{t("tour.invite.body")}</span>
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-1">
        <Button
          variant="ghost"
          onClick={() => {
            tourInviteStore.set(false);
            markTourSeen();
          }}
        >
          {t("tour.invite.never")}
        </Button>
        <Button variant="ghost" onClick={() => tourInviteStore.set(false)}>
          {t("tour.invite.later")}
        </Button>
        <Button
          variant="primary"
          onClick={() => {
            tourInviteStore.set(false);
            startTour();
          }}
        >
          {t("tour.invite.start")}
        </Button>
      </div>
    </section>
  );
}
