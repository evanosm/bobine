import { createStore } from "../../lib/store";

/** Petites fenêtres du menu Aide : nouveautés et journal des messages (R-12, R-15). */
export type HelpDialog = "whatsNew" | "notices";

export const helpDialogStore = createStore<HelpDialog | null>(null);
