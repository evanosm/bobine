import { createStore } from "../../lib/store";

const KEY = "bobine.ai.hostedNoticeSeen";

function readSeen(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

/** L'information sur ce qui part chez Anthropic a été montrée (réglage de cette machine). */
export const hostedNoticeSeen = createStore<boolean>(readSeen());

export function markHostedNoticeSeen(): void {
  hostedNoticeSeen.set(true);
  try {
    localStorage.setItem(KEY, "1");
  } catch {
    // stockage indisponible : l'information revient au prochain lancement
  }
}
