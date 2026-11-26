import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { exportStatusStore, isExporting } from "../export/exportStore";
import { tourInviteStore, tourStore } from "../tour/tour";
import { Button } from "../ui/Button";
import { updateNoticeShown, updateStore } from "../updates/updates";
import { consentStore, openAccount, setConsent } from "./account";

/**
 * Question sur la mesure d'usage (V8, knowledge/13 §9), posée une fois, en bas à gauche : une
 * carte qui ne bloque rien. Elle s'efface devant la découverte guidée (V9), un export en cours,
 * l'invitation à la découverte (une seule carte à la fois en bas à gauche) et la notification de
 * mise à jour, puis revient. Sans réponse, rien n'est mesuré.
 */
export function ConsentNotice() {
  const { t } = useTranslation();
  const consent = useStore(consentStore);
  const tour = useStore(tourStore);
  const inviting = useStore(tourInviteStore);
  const touring = tour !== null || inviting;
  const exporting = isExporting(useStore(exportStatusStore));
  const update = useStore(updateStore);
  if (consent !== null || touring || exporting || updateNoticeShown(update)) return null;
  return (
    <section
      aria-label={t("consent.title")}
      className="fixed bottom-3 left-3 z-40 flex w-80 flex-col gap-2 rounded-lg bg-overlay/95 p-3 text-sm shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150"
    >
      <h2 className="font-medium text-fg">{t("consent.title")}</h2>
      <p className="text-2xs text-fg-muted">{t("consent.body")}</p>
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          className="text-2xs text-fg-muted underline-offset-2 hover:text-fg hover:underline"
          onClick={openAccount}
        >
          {t("consent.details")}
        </button>
        <div className="flex gap-1">
          <Button onClick={() => void setConsent(false)}>{t("consent.decline")}</Button>
          <Button onClick={() => void setConsent(true)}>{t("consent.accept")}</Button>
        </div>
      </div>
    </section>
  );
}
