import type { Clip, PropPath } from "../bindings";
import { tk } from "../i18n";

/**
 * Chemins de propriétés : un `PropPath` peut être un OBJET (`{ text_animator: { animator,
 * param } }` pour un animateur de texte). Deux objets égaux ne sont pas `===` : on compare et on
 * indexe toujours par `propKey`.
 */

/** Les propriétés simples (« opacity », « position »…) : une chaîne. */
export type SimpleProp = Exclude<PropPath, object>;

/** Paramètre d'un animateur de texte (0.3) : `{ text_animator: { animator, param } }`. */
export type TextAnimatorProp = { text_animator: { animator: string; param: string } };

export function isTextAnimatorProp(prop: PropPath): prop is TextAnimatorProp {
  return typeof prop === "object" && prop !== null && "text_animator" in prop;
}

export function textAnimatorProp(animator: string, param: string): TextAnimatorProp {
  return { text_animator: { animator, param } };
}

/** Clé texte stable d'une propriété (sélection, clés React, comparaisons). */
export function propKey(prop: PropPath): string {
  if (isTextAnimatorProp(prop))
    return `textAnimator:${prop.text_animator.animator}:${prop.text_animator.param}`;
  return prop;
}

export function sameProp(a: PropPath, b: PropPath): boolean {
  return propKey(a) === propKey(b);
}

/** Nom affiché d'une propriété : « Opacité », « Lettres · Décalage ». */
export function propLabel(prop: PropPath, clip?: Clip): string {
  if (isTextAnimatorProp(prop)) {
    const list = clip?.source.type === "text" ? (clip.source.animators ?? []) : [];
    const index = list.findIndex((a) => a.id === prop.text_animator.animator);
    const name = list[index]?.name || tk("textAnimators.defaultName", { n: index + 1 });
    return `${name} · ${tk(`textAnimators.params.${prop.text_animator.param}`)}`;
  }
  return tk(`agentSummary.props.${prop}`);
}
