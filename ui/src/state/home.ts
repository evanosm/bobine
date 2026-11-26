import { createStore } from "../lib/store";

/**
 * Store gardé dans `sessionStorage` : il survit au rechargement de la page (hot reload en
 * développement), pas au redémarrage de l'app. Sans lui, un rechargement pendant le montage
 * réaffichait l'écran d'accueil.
 */
function sessionStore(key: string, initial: boolean) {
  let value = initial;
  try {
    const saved = sessionStorage.getItem(key);
    if (saved !== null) value = saved === "true";
  } catch {
    // Stockage indisponible : valeur par défaut.
  }
  const store = createStore(value);
  store.subscribe(() => {
    try {
      sessionStorage.setItem(key, String(store.get()));
    } catch {
      // Stockage indisponible : l'état reste en mémoire.
    }
  });
  return store;
}

/** Écran d'accueil affiché (au lancement, menu Fichier, palette). */
export const homeStore = sessionStore("bobine.home", true);

/** Un projet a été créé ou ouvert pendant cette session : l'accueil peut se refermer dessus. */
export const projectOpenedStore = sessionStore("bobine.projectOpened", false);
