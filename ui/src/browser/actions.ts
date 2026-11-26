import { useEffect } from "react";
import { type Action, registerActions, useActions } from "../actions/registry";
import { isPanelOpen } from "../layout/store";
import { useStore } from "../lib/store";
import { previewStore, stopPreview } from "./preview";
import { addFolderWithDialog, browserPanelId, browserStore, openAccessInPanel } from "./store";

/**
 * Actions du panneau Fichiers (0.3) : palette, menus et raccourcis en dérivent. Une action
 * « Ouvrir … dans un panneau » par accès rapide, réenregistrée quand la liste ou un nom change.
 */
export function useBrowserActions(): void {
  const list: Action[] = [
    {
      id: "browser.addFolder",
      labelKey: "actions.browser.addFolder",
      group: "file",
      run: () => void addFolderWithDialog(),
    },
    {
      id: "browser.stopPreview",
      labelKey: "actions.browser.stopPreview",
      group: "playback",
      run: stopPreview,
      enabled: () => previewStore.get().path != null,
    },
  ];
  useActions(list);

  const accesses = useStore(browserStore).config.accesses;
  const key = accesses.map((a) => `${a.id}:${a.name}`).join("|");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume ids et noms des accès rapides
  useEffect(
    () =>
      registerActions(
        accesses.map(
          (access): Action => ({
            id: `browser.openPanel.${access.id}`,
            labelKey: "actions.browser.openPanel",
            labelValues: { name: access.name },
            group: "window",
            run: () => openAccessInPanel(access.id),
            checked: () => isPanelOpen(browserPanelId(access.id)),
          }),
        ),
      ),
    [key],
  );
}
