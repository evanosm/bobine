import i18n from "../i18n";
import { notify } from "../lib/notifications";
import { deleteNamedLayout, layoutStore, resetLayout, restoreLayoutState } from "./store";

/**
 * Réinitialiser ou supprimer un layout s'applique tout de suite (pas de confirmation), mais une
 * notice propose « Annuler » : Ctrl+Z ne couvre que le projet, pas l'arrangement des panneaux.
 */
function withUndo(change: () => void, message: string): void {
  const previous = layoutStore.get();
  change();
  notify("ok", message, {
    label: i18n.t("layouts.undo"),
    run: () => restoreLayoutState(previous),
  });
}

export function resetLayoutUndoable(): void {
  withUndo(resetLayout, i18n.t("layouts.resetDone"));
}

export function deleteNamedLayoutUndoable(name: string): void {
  withUndo(() => deleteNamedLayout(name), i18n.t("layouts.deleted", { name }));
}
