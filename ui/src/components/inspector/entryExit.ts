import type { Animatable, Clip, Command_Deserialize, Rational } from "../../bindings";
import {
  type AnimationOptions,
  animationCommands,
  isCascade,
  type TextAnimation,
  unitCount,
} from "../../project/textPresets";
import { FLICKS_PER_SECOND, flicksToSeconds } from "../../time";
import type { PreviewWindow } from "./animationPreview";

/**
 * Entrée et sortie appliquées au clic (audit 04, recommandation 2) : choisir une autre vignette
 * REMPLACE l'animation du même côté au lieu de s'y empiler. Fonctions pures, testées.
 */

type Side = "in" | "out";
type Prop = "opacity" | "scale" | "position" | "text_reveal";

/** Plage (flicks relatifs au clip) qu'occupe l'animation de ce côté. */
export function sideWindow(
  clip: Clip,
  animation: TextAnimation,
  side: Side,
  options: AnimationOptions,
): { from: number; to: number } {
  let length = Math.min(Math.round(options.duration * FLICKS_PER_SECOND), clip.duration);
  if (isCascade(animation) && clip.source.type === "text") {
    const unit = animation === "cascadeWords" ? "word" : "letter";
    const count = Math.max(1, unitCount(clip.source.text, unit));
    length = Math.min(Math.round(options.delay * FLICKS_PER_SECOND) * count, clip.duration);
  }
  return side === "in"
    ? { from: 0, to: length }
    : { from: clip.duration - length, to: clip.duration };
}

function animOfProp(clip: Clip, prop: Prop): Animatable<unknown> | null | undefined {
  if (prop === "opacity") return clip.props.opacity;
  if (prop === "scale") return clip.props.transform.scale;
  if (prop === "position") return clip.props.transform.position;
  return clip.source.type === "text" ? clip.source.reveal : null;
}

/** Retire les keyframes de la plage ; la valeur posée est celle de la plage côté clip. */
function cleaned<T>(anim: Animatable<T>, from: number, to: number, side: Side): Animatable<T> {
  if (anim.type !== "keyframed") return anim;
  const kept = anim.value.filter((k) => k.time < from || k.time > to);
  if (kept.length > 0) return { type: "keyframed", value: kept };
  const removed = anim.value.filter((k) => k.time >= from && k.time <= to);
  // Une entrée finit sur la valeur posée, une sortie en part.
  const rest = side === "in" ? removed[removed.length - 1] : removed[0];
  return rest ? { type: "static", value: rest.value } : anim;
}

/**
 * Commandes d'une entrée ou d'une sortie : retire celle déjà posée de ce côté, puis pose la
 * nouvelle. `none` retire seulement.
 */
export function replaceAnimationCommands(
  clip: Clip,
  animation: TextAnimation,
  side: Side,
  fps: Rational,
  options: AnimationOptions,
): Command_Deserialize[] {
  const { from, to } = sideWindow(clip, animation, side, options);
  const props: Prop[] = ["opacity", "scale", "position", "text_reveal"];
  const removals: Command_Deserialize[] = [];
  for (const prop of props) {
    const anim = animOfProp(clip, prop);
    if (anim?.type !== "keyframed") continue;
    for (const k of anim.value)
      if (k.time >= from && k.time <= to)
        removals.push({ type: "RemoveKeyframe", clip: clip.id, prop, time: k.time });
  }
  const p = clip.props;
  const clean: Clip = {
    ...clip,
    props: {
      ...p,
      opacity: cleaned(p.opacity, from, to, side),
      transform: {
        ...p.transform,
        scale: cleaned(p.transform.scale, from, to, side),
        position: cleaned(p.transform.position, from, to, side),
      },
    },
  };
  return [...removals, ...animationCommands(clean, animation, side, fps, options)];
}

/** Plage à rejouer en aperçu (secondes de séquence). */
export function previewWindow(
  clip: Clip,
  animation: TextAnimation,
  side: Side,
  options: AnimationOptions,
): PreviewWindow {
  const { from, to } = sideWindow(clip, animation, side, options);
  // Un peu avant et après : on voit le clip arriver puis se poser.
  const margin = Math.round(0.15 * FLICKS_PER_SECOND);
  const start = Math.max(0, from - margin);
  const end = Math.min(clip.duration, to + margin);
  return {
    start: flicksToSeconds(clip.timeline_start + start),
    end: flicksToSeconds(clip.timeline_start + end - 1),
  };
}
