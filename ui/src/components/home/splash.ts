/**
 * Fin du logo de lancement (V1) : le splash de `index.html` disparaît en fondu dès que l'UI est
 * prête (`ui:ready`), où qu'en soit son animation (800 ms au plus, jamais attendue). Avant
 * 300 ms, ses facettes n'ont pas encore bougé : seul le fondu se voit.
 */
const FADE_MS = 200;

export function hideSplash(doc: Document = document): void {
  const splash = doc.getElementById("splash");
  if (!splash) return;
  splash.classList.add("hidden");
  setTimeout(() => splash.remove(), FADE_MS + 50);
}
