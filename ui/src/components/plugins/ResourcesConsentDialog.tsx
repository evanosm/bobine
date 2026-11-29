import { useTranslation } from "react-i18next";
import { consentStore } from "../../extensions/resources";
import { useStore } from "../../lib/store";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";

/**
 * Accord avant le premier téléchargement des ressources d'un plugin (0.6.6-R) : nom du plugin,
 * fichiers et taille. Fermer sans accepter vaut refus (le plugin reçoit `refused`).
 */
export function ResourcesConsentDialog() {
  const { t, i18n } = useTranslation();
  const request = useStore(consentStore);
  if (!request) return null;
  const size = formatBytes(request.total, i18n.language);
  return (
    <Dialog
      onClose={() => request.answer(false)}
      title={t("extensions.resources.title", { plugin: request.plugin })}
      description={t("extensions.resources.body", { plugin: request.plugin, size })}
      actions={
        <>
          <Button variant="ghost" onClick={() => request.answer(false)}>
            {t("extensions.resources.later")}
          </Button>
          <Button variant="primary" onClick={() => request.answer(true)}>
            {t("extensions.resources.accept", { size })}
          </Button>
        </>
      }
    >
      <ul className="flex flex-col gap-1 text-sm">
        {request.items.map((item) => (
          <li key={item.id} className="flex items-baseline gap-3">
            <span className="min-w-0 flex-1 truncate text-fg" title={item.path}>
              {item.path}
            </span>
            <span className="tabular shrink-0 text-fg-muted">
              {formatBytes(item.size, i18n.language)}
            </span>
          </li>
        ))}
      </ul>
      <p className="text-sm text-fg-muted">{t("extensions.resources.kept")}</p>
    </Dialog>
  );
}
