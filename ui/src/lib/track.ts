import { commands, type EventName, type EventProp } from "../bindings";

/**
 * Mesure d'usage (V8, knowledge/13 §9) : un événement de la liste fermée `EventName`, des
 * propriétés courtes (nombres, booléens, mots). Rust ne met rien en file sans le « oui » de
 * l'utilisateur ; ici on ne fait jamais échouer l'appelant.
 */
export function track(name: EventName, properties: Record<string, EventProp> = {}): void {
  try {
    void commands.trackEvent(name, properties).catch(() => undefined);
  } catch {
    // Hors de Tauri (tests) : pas de mesure.
  }
}
