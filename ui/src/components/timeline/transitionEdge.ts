import type { Command_Deserialize, Rational, Track } from "../../bindings";
import i18n from "../../i18n";
import { formatNumber } from "../../lib/format";
import { flicksToSeconds, secondsToFlicks } from "../../time";
import { transitionDurationAt, transitionMaxSeconds, transitionSpan } from "./geometry";
import type { Drag } from "./timelineModel";

/**
 * Durée d'une transition réglée en glissant un de ses bords sur la timeline (US-3.8). Fonctions
 * pures : début du geste, aperçu, transaction du relâchement. La transition reste centrée sur
 * la coupe, les deux bords s'écartent ensemble.
 */
type EdgeDrag = Extract<Drag, { kind: "transitionEdge" }>;

/** Geste qui commence sur le bord `edge` de la transition `id` de `track`. */
export function startTransitionEdge(
  track: Track,
  id: string,
  edge: "start" | "end",
  startX: number,
): EdgeDrag | null {
  const transition = track.transitions?.find((x) => x.id === id);
  const span = transition ? transitionSpan(track, transition) : null;
  if (!transition || !span) return null;
  const origin = flicksToSeconds(transition.duration);
  return {
    kind: "transitionEdge",
    id,
    edge,
    cut: span.cut,
    max: Math.max(origin, transitionMaxSeconds(track, transition)),
    startX,
    origin,
    seconds: origin,
    moved: false,
  };
}

/** Pointeur à l'instant `t` (secondes) : nouvelle durée prévue, gardée dans `d`. */
export function moveTransitionEdge(d: EdgeDrag, x: number, t: number, fps: Rational): number {
  d.moved = d.moved || Math.abs(x - d.startX) > 1;
  if (d.moved) d.seconds = transitionDurationAt(d.cut, d.edge, t, fps, d.max);
  return d.seconds;
}

/**
 * Relâchement : UNE commande `SetTransitionParams` (la même que l'Inspector), pour garder le
 * resserrement des clips quand la matière manque (`make_room`). Rien si la durée n'a pas changé.
 */
export function transitionEdgeCommands(d: EdgeDrag): Command_Deserialize[] {
  if (!d.moved || Math.abs(d.seconds - d.origin) < 1e-6) return [];
  return [
    {
      type: "SetTransitionParams",
      transition: d.id,
      kind: null,
      duration: secondsToFlicks(d.seconds),
      direction: null,
      easing: null,
    },
  ];
}

/** Infobulle du geste : « Transition de 1,50 s · 45 images » (virgule en français). */
export function transitionTip(seconds: number, fps: Rational): string {
  const frames = Math.round((seconds * fps.num) / fps.den);
  return i18n.t("timeline.transitionTip", { seconds: formatNumber(seconds, 2), frames });
}
