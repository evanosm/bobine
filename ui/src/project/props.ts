import type { Clip, MaskParam, PaddingSide, PropPath } from "../bindings";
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

/** Paramètre d'un effet de la pile (0.5) : `{ effect: { effect, param } }`. */
export type EffectProp = { effect: { effect: string; param: string } };

export function isEffectProp(prop: PropPath): prop is EffectProp {
  return typeof prop === "object" && prop !== null && "effect" in prop;
}

export function effectProp(effect: string, param: string): EffectProp {
  return { effect: { effect, param } };
}

/** Paramètre d'un comportement (0.6) : `{ behavior: { behavior, param } }`. */
export type BehaviorProp = { behavior: { behavior: string; param: string } };

export function isBehaviorProp(prop: PropPath): prop is BehaviorProp {
  return typeof prop === "object" && prop !== null && "behavior" in prop;
}

export function behaviorProp(behavior: string, param: string): BehaviorProp {
  return { behavior: { behavior, param } };
}

/** Réglage d'un masque (0.6) : `{ mask: { mask, param } }`. */
export type MaskProp = { mask: { mask: string; param: MaskParam } };

export function isMaskProp(prop: PropPath): prop is MaskProp {
  return typeof prop === "object" && prop !== null && "mask" in prop;
}

export function maskProp(mask: string, param: MaskParam): MaskProp {
  return { mask: { mask, param } };
}

/** Marge d'un côté d'un groupe rangé (0.6-G) : `{ layout_padding: { side } }`. */
export type LayoutPaddingProp = { layout_padding: { side: PaddingSide } };

export function isLayoutPaddingProp(prop: PropPath): prop is LayoutPaddingProp {
  return typeof prop === "object" && prop !== null && "layout_padding" in prop;
}

export function layoutPaddingProp(side: PaddingSide): LayoutPaddingProp {
  return { layout_padding: { side } };
}
/** Clé texte stable d'une propriété (sélection, clés React, comparaisons). */
export function propKey(prop: PropPath): string {
  if (isTextAnimatorProp(prop))
    return `textAnimator:${prop.text_animator.animator}:${prop.text_animator.param}`;
  if (isEffectProp(prop)) return `effect:${prop.effect.effect}:${prop.effect.param}`;
  if (isBehaviorProp(prop)) return `behavior:${prop.behavior.behavior}:${prop.behavior.param}`;
  if (isLayoutPaddingProp(prop)) return `layoutPadding:${prop.layout_padding.side}`;
  if (isMaskProp(prop)) return `mask:${prop.mask.mask}:${prop.mask.param}`;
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
  if (isEffectProp(prop)) {
    const effect = (clip?.props.effects ?? []).find((e) => e.id === prop.effect.effect);
    const name = effect ? tk(`effects.kinds.${effect.kind}`) : tk("effects.title");
    return `${name} · ${tk(`effects.params.${prop.effect.param}`)}`;
  }
  if (isBehaviorProp(prop)) {
    const found = (clip?.props.behaviors ?? []).find((b) => b.id === prop.behavior.behavior);
    const name = found ? tk(`behaviors.kinds.${found.kind}`) : "";
    const param = tk(`behaviors.params.${prop.behavior.param}`);
    return name ? `${name} · ${param}` : param;
  }
  if (isLayoutPaddingProp(prop)) return tk(`group.padding.${prop.layout_padding.side}`);
  if (isMaskProp(prop)) {
    const index = (clip?.props.masks ?? []).findIndex((m) => m.id === prop.mask.mask);
    return `${tk("masks.name", { n: index + 1 })} · ${tk(`masks.params.${prop.mask.param}`)}`;
  }
  return tk(`agentSummary.props.${prop}`);
}
