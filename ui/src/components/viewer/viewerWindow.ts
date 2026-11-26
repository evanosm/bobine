import { emitTo, listen } from "@tauri-apps/api/event";
import type { Action } from "../../actions/registry";
import { commands, events } from "../../bindings";
import i18n from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";

/**
 * Viewer détaché (0.3.3) : l'image du lecteur dans sa propre fenêtre (`?window=viewer`), pour
 * la mettre sur un autre écran. Le moteur dessine dans la surface de cette fenêtre ; la fenêtre
 * principale garde le transport et tout l'état. La fenêtre détachée ne fait que relayer ses
 * touches (`viewer-key`) : Espace, J/K/L… agissent comme dans la fenêtre principale.
 * Pas de persistance : au lancement, le viewer est toujours rattaché.
 */
export const viewerDetachedStore = createStore(false);

/** Touche relayée par la fenêtre du viewer vers la fenêtre principale. */
export const VIEWER_KEY_EVENT = "viewer-key";

export type RelayedKey = {
  type: "keydown" | "keyup";
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  repeat: boolean;
};

export function relayedKey(e: KeyboardEvent): RelayedKey {
  return {
    type: e.type === "keyup" ? "keyup" : "keydown",
    key: e.key,
    code: e.code,
    ctrlKey: e.ctrlKey,
    metaKey: e.metaKey,
    altKey: e.altKey,
    shiftKey: e.shiftKey,
    repeat: e.repeat,
  };
}

/**
 * Touches gardées par la fenêtre du viewer : F (plein écran) et Échap quand elle est en
 * plein écran (en sortir). Tout le reste part vers la fenêtre principale.
 */
export function keyStaysInViewerWindow(e: RelayedKey, fullscreen: boolean): boolean {
  const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
  if (plain && e.key.toLowerCase() === "f") return true;
  return e.key === "Escape" && fullscreen;
}

let pending = false;

/** Ouvre le viewer dans sa fenêtre. Échec (surface refusée) : il reste ici, avec une notice. */
export async function detachViewer(): Promise<void> {
  if (viewerDetachedStore.get() || pending) return;
  pending = true;
  try {
    await commands.detachViewer();
    viewerDetachedStore.set(true);
  } catch {
    notify("error", i18n.t("viewer.detached.failed"));
  } finally {
    pending = false;
  }
}

/** Ferme la fenêtre du viewer : l'image revient (l'état suit l'événement de fermeture). */
export function attachViewer(): void {
  void commands.attachViewer().catch(() => {
    // Fenêtre déjà fermée : l'événement de fermeture a remis l'état.
  });
}

let started = false;

/** Fenêtre principale : suit la fermeture de la fenêtre du viewer et rejoue ses touches. */
export function startViewerWindowSync(): void {
  if (started) return;
  started = true;
  void events.viewerWindowClosed.listen(() => viewerDetachedStore.set(false));
  void listen<RelayedKey>(VIEWER_KEY_EVENT, (e) => replayKey(e.payload));
}

/** Rejoue une touche relayée comme si elle était tapée ici (raccourcis du registre). */
export function replayKey(key: RelayedKey): void {
  const { type, ...init } = key;
  window.dispatchEvent(new KeyboardEvent(type, { ...init, bubbles: true, cancelable: true }));
}

/** Fenêtre du viewer : envoie une touche à la fenêtre principale. */
export function sendKeyToMain(key: RelayedKey): void {
  void emitTo("main", VIEWER_KEY_EVENT, key).catch(() => {});
}

/** Actions du registre (menu Fenêtre, palette, « … » du viewer) : une seule est active à la fois. */
export const viewerWindowActions: Action[] = [
  {
    id: "window.detachViewer",
    labelKey: "actions.window.detachViewer",
    group: "window",
    run: () => void detachViewer(),
    enabled: () => !viewerDetachedStore.get(),
  },
  {
    id: "window.attachViewer",
    labelKey: "actions.window.attachViewer",
    group: "window",
    run: attachViewer,
    enabled: () => viewerDetachedStore.get(),
  },
];
