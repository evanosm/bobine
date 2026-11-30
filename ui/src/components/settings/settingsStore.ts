import { createStore } from "../../lib/store";
import type { PrefSection } from "../../settings/prefs";

/** Rubriques de la fenêtre Réglages : celles des définitions, plus les Raccourcis et la Marque
 * (écrans à part). */
export type SettingsSection = PrefSection | "shortcuts" | "brand";

export type SettingsState = { open: boolean; section: SettingsSection };

export const settingsStore = createStore<SettingsState>({ open: false, section: "general" });

/** Ouvre la fenêtre Réglages (⌘,), sur une rubrique si on en demande une. */
export function openSettings(section?: SettingsSection): void {
  settingsStore.set((state) => ({ open: true, section: section ?? state.section }));
}

export function closeSettings(): void {
  settingsStore.set((state) => ({ ...state, open: false }));
}
