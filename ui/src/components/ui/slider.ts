/**
 * Touches qui changent la valeur d'un `<input type="range">`. Un curseur natif valide au
 * relâchement de l'une d'elles, pas sur Tab ou une autre touche (audit panels-5).
 */
const SLIDER_KEYS = new Set([
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);

export function isSliderKey(key: string): boolean {
  return SLIDER_KEYS.has(key);
}
