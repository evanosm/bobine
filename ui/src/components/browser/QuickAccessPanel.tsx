import type { ComponentType } from "react";
import { useTranslation } from "react-i18next";
import {
  accessOfPanel,
  browserLoaded,
  browserStore,
  placeById,
  tagColor,
} from "../../browser/store";
import i18n from "../../i18n";
import { closePanel } from "../../layout/store";
import { isInstancePanel } from "../../layout/tree";
import { useStore } from "../../lib/store";
import type { PanelDef } from "../../panels/registry";
import { Button } from "../ui/Button";
import { AlertIcon, FolderIcon } from "../ui/icons";
import { BrowserContent } from "./BrowserContent";

/** Un composant par panneau d'accès rapide, gardé : le changer remonterait le panneau. */
const components = new Map<string, ComponentType>();

function componentFor(panelId: string, accessId: string): ComponentType {
  const known = components.get(panelId);
  if (known) return known;
  // biome-ignore lint/correctness/noComponentHookFactories: un composant par panneau, créé une seule fois puis gardé dans `components`
  function QuickAccessPanel() {
    return <QuickAccessView panelId={panelId} accessId={accessId} />;
  }
  components.set(panelId, QuickAccessPanel);
  return QuickAccessPanel;
}

/**
 * Panneau d'instance `browser:<id>` (« Ouvrir dans un panneau ») : son nom et sa couleur sont
 * ceux de l'accès rapide. `undefined` pour tout autre id.
 */
export function quickAccessPanel(panelId: string): PanelDef | undefined {
  const accessId = accessOfPanel(panelId);
  if (!accessId || !isInstancePanel(panelId)) return undefined;
  const access = browserStore.get().config.accesses.find((a) => a.id === accessId);
  return {
    id: panelId,
    titleKey: "panels.files",
    label:
      access?.name ??
      (browserLoaded.get() ? i18n.t("browser.removedPanel") : i18n.t("panels.files")),
    ...(access ? { tint: tagColor(access.color) } : {}),
    icon: FolderIcon,
    component: componentFor(panelId, accessId),
  };
}

function QuickAccessView({ panelId, accessId }: { panelId: string; accessId: string }) {
  const { t } = useTranslation();
  useStore(browserStore);
  const loaded = useStore(browserLoaded);
  const place = placeById(accessId);
  if (!loaded) return null;
  if (!place) {
    // Accès rapide supprimé (ou layout venu d'une autre machine) : le panneau le dit.
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <AlertIcon size={24} className="text-fg-subtle" aria-hidden />
        <p className="text-md text-fg">{t("browser.removedPanel")}</p>
        <p className="max-w-64 text-sm text-fg-muted">{t("browser.removedPanelHint")}</p>
        <Button className="mt-2" onClick={() => closePanel(panelId)}>
          {t("browser.closePanel")}
        </Button>
      </div>
    );
  }
  return (
    <div className="@container flex min-h-0 min-w-0 flex-1 flex-col">
      <BrowserContent place={place} instance={panelId} />
    </div>
  );
}
