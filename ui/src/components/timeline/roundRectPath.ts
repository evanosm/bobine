/**
 * Ajoute un rectangle arrondi au chemin en cours du canvas, sans jamais lever d'erreur.
 *
 * `ctx.roundRect` LÈVE une exception sur un rayon négatif (« Radius value -0.007 is negative ») :
 * en dézoomant, un clip étroit dont on retire une marge (`w - 2`, `w - 1.5`) prend une largeur
 * négative, donc un rayon négatif, et l'exception interrompait toute l'image de la timeline
 * (éléments qui disparaissent ou clignotent, 0.6.2). Ici : rien n'est ajouté pour une taille nulle
 * ou négative, et le rayon reste entre 0 et la moitié du plus petit côté.
 */
export function roundRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): boolean {
  if (!(w > 0) || !(h > 0) || !Number.isFinite(x) || !Number.isFinite(y)) return false;
  ctx.roundRect(x, y, w, h, safeRadius(r, w, h));
  return true;
}

/** Rayon utilisable : entre 0 et la moitié du plus petit côté (0 si une valeur n'est pas finie). */
export function safeRadius(r: number, w: number, h: number): number {
  const radius = Math.min(r, w / 2, h / 2);
  return Number.isFinite(radius) && radius > 0 ? radius : 0;
}
