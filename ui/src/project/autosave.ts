import { commands, events, type RecoveryEntry_Serialize } from "../bindings";
import { createStore } from "../lib/store";
import { projectStore } from "./useProject";

/**
 * Sauvegarde automatique : une copie de secours du projet ouvert, écrite par Rust (`recovery.rs`)
 * moins de deux secondes après chaque modification, jamais dans le fichier de l'utilisateur ni sur
 * son état « modifié ». L'UI n'a plus de minuterie : elle affiche seulement l'heure de la dernière
 * copie (`lastBackupStore`) que Rust annonce.
 */

/** Une copie de secours (`recovery.rs`) ; `saved_at` en secondes depuis 1970. */
export type RecoveryEntry = RecoveryEntry_Serialize;

export const recoveryApi = {
  list: (keepDays: number) => commands.listRecoveries(keepDays),
  restore: (key: string) => commands.restoreRecovery(key),
  discard: (key: string) => commands.discardRecovery(key),
};

/** Date de la dernière copie de ce projet (mention discrète), `null` avant la première. */
export const lastBackupStore = createStore<Date | null>(null);

/** Suit les copies écrites (une fois, au lancement de l'app). Renvoie la fonction d'arrêt. */
export function startAutosave(): () => void {
  // Projet enregistré (plus « modifié ») : la mention disparaît, la copie est effacée côté Rust.
  const unsubscribe = projectStore.subscribe(() => {
    if (!projectStore.get().status?.dirty) lastBackupStore.set(null);
  });
  const listening = events.backupWritten.listen(({ payload }) => {
    lastBackupStore.set(new Date(payload.saved_at * 1000));
  });
  return () => {
    unsubscribe();
    void listening.then((stop) => stop());
  };
}
