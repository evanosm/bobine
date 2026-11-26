import type { ClipSource, TextSource } from "../bindings";

/**
 * Ce que montre un clip (V3) : un média ou un texte. Un clip texte n'a
 * pas de média : ces fonctions évitent de lire `source.id` sur un clip qui n'en a pas.
 */
type WithSource = { source: ClipSource };

/** Id du média lu par le clip, `null` pour un texte. */
export function mediaOf(clip: WithSource): string | null {
  return clip.source.type === "media" ? clip.source.id : null;
}

export function textOf(clip: WithSource): TextSource | null {
  return clip.source.type === "text" ? clip.source : null;
}

/** Vrai pour un clip dessiné par Bobine (texte) : taille en pixels de séquence. */
export function isGraphic(clip: WithSource): boolean {
  return clip.source.type !== "media";
}
