/**
 * Menu contextuel du navigateur (Recharger, Inspecter…) : jamais dans l'app, comme une app
 * native (refonte UI). Seuls les champs de texte le gardent (copier, coller, correcteur).
 * Nos menus contextuels (Radix, timeline) appellent déjà `preventDefault` : on ne touche
 * pas à un événement déjà traité.
 */
export function allowsBrowserContextMenu(target: EventTarget | null): boolean {
  if (!target || typeof (target as Element).closest !== "function") return false;
  const element = target as Element;
  return (
    element.closest(
      'input:not([type="checkbox"], [type="radio"], [type="range"], [type="color"], [type="button"]), textarea, [contenteditable]:not([contenteditable="false"])',
    ) !== null
  );
}

/** À poser une fois au démarrage. En dev, Maj + clic droit garde « Inspecter ». */
export function blockBrowserContextMenu(root: Document, dev: boolean): void {
  root.addEventListener("contextmenu", (event) => {
    if (event.defaultPrevented || allowsBrowserContextMenu(event.target)) return;
    if (dev && event.shiftKey) return;
    event.preventDefault();
  });
}
