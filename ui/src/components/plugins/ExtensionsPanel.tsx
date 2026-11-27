import { useTranslation } from "react-i18next";
import { chooseAndInspect, pluginsTabStore } from "../../extensions/extensions";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Segmented } from "../ui/Segmented";
import { BrowseList } from "./BrowseList";
import { InstalledList } from "./InstalledList";

/**
 * Onglet Extensions de la bibliothèque (2026-11-26, demande de l'utilisateur) : la marketplace et les
 * extensions installées à côté du montage, sans dialogue. Mêmes listes que « Mes extensions »
 * (`PluginsDialog`), qui reste pour l'écran d'export, sans bibliothèque.
 */
export function ExtensionsPanel() {
  const { t } = useTranslation();
  const tab = useStore(pluginsTabStore);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
      <Segmented
        label={t("extensions.title")}
        value={tab}
        onChange={(next) => pluginsTabStore.set(next)}
        options={[
          { value: "browse", label: t("extensions.tabs.browse") },
          { value: "installed", label: t("extensions.tabs.installed") },
        ]}
      />
      {tab === "installed" ? <InstalledList /> : <BrowseList />}
      <Button
        variant="ghost"
        className="mt-auto self-start"
        onClick={() => void chooseAndInspect(false)}
      >
        {t("extensions.installFile")}
      </Button>
    </div>
  );
}
