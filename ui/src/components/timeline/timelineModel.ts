import type { Animatable, Clip, KeyframeRef, Rational } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { groupCount } from "../../project/groups";
import { playheadStore } from "../../project/playhead";
import { sourceStore } from "../../project/source";
import { activeSequence, projectStore } from "../../project/useProject";
import { formatTimecode } from "../../time";
import { hitGroupIcon, type Row, type View } from "./geometry";
import { isLanded, landedProgress, landedStore } from "./landed";
import { settleProgress, settleStore } from "./settle";

/**
 * Types et fonctions pures partagés par les modules de la timeline (gestes, dépôts, menus,
 * dessin). Rien ici ne lit React.
 *
 * Pendant un glissement, rien n'est envoyé : un « fantôme » montre le résultat, et UNE
 * transaction part au relâchement (une étape d'annulation, validée par `dispatch`).
 */
export type Drag =
  | { kind: "scrub" }
  | { kind: "marker"; id: string; startX: number; origin: number; time: number; moved: boolean }
  | {
      kind: "move";
      anchor: Clip;
      anchorRow: Row;
      ids: string[];
      startX: number;
      delta: number;
      targetRow: Row | null;
      /** Piste d'arrivée de chaque clip qui change de piste (`trackShift.ts`). */
      targets: Map<string, string>;
      moved: boolean;
      /** Aucune place libre à cet endroit : le relâchement ne fait rien. */
      blocked?: boolean;
      /** Clic sans glisser sur un clip d'une sélection multiple : la réduit à son groupe. */
      collapse: string[] | null;
      /** Clic sans glisser sur une mini-barre d'un dossier replié (0.6.1) : cet enfant, choisi
       * sans ouvrir le dossier. */
      mini?: string | null;
    }
  | {
      kind: "trim";
      clip: Clip;
      edge: "start" | "end";
      ripple: boolean;
      /** Alt sur le bord droit (0.6.5) : étirer (la vitesse suit) au lieu de rogner. */
      stretch: boolean;
      startX: number;
      delta: number;
      moved: boolean;
    }
  | { kind: "marquee"; x0: number; y0: number; base: string[] }
  | { kind: "roll"; left: Clip; right: Clip; startX: number; delta: number }
  | { kind: "slip"; clip: Clip; startX: number; delta: number }
  | { kind: "slide"; clip: Clip; startX: number; delta: number }
  // V4 : poignée de fondu (coin supérieur) et ligne de volume (rubber band).
  | {
      kind: "fade";
      clip: Clip;
      edge: "in" | "out";
      startX: number;
      seconds: number;
      moved: boolean;
    }
  | { kind: "volume"; clip: Clip; startY: number; deltaDb: number; moved: boolean }
  // US-3.8 : bord d'une transition glissé, sa durée prévue (secondes, centrée sur la coupe).
  | {
      kind: "transitionEdge";
      id: string;
      edge: "start" | "end";
      cut: number;
      max: number;
      startX: number;
      origin: number;
      seconds: number;
      moved: boolean;
    }
  // V5 : keyframes (glisser, Alt+glisser un bord pour étirer, segment, rectangle).
  | {
      kind: "keys";
      refs: KeyframeRef[];
      startX: number;
      delta: number;
      moved: boolean;
      /** Clic simple (sans modificateur) : ouvre le popover d'easing au relâchement. */
      popover: { x: number; y: number } | null;
    }
  | {
      kind: "keyScale";
      refs: KeyframeRef[];
      /** Bord fixe et bord saisi (secondes de la séquence, aperçu). */
      pivot: number;
      edge: number;
      /** Bord fixe (flicks de la séquence) et écart du bord saisi : la commande, exacte. */
      pivotFlicks: number;
      span: number;
      startX: number;
      factor: number;
      /** Facteurs extrêmes qui gardent chaque keyframe dans son clip. */
      bounds: [number, number];
      moved: boolean;
    }
  | { kind: "segment"; at: { x: number; y: number } }
  | { kind: "keyMarquee"; x0: number; y0: number; base: KeyframeRef[] };

/** Élément visé par le clic droit (V4) : une poignée de fondu ou une transition. */
export type MenuTarget =
  | { type: "fade"; clip: string; edge: "in" | "out"; kind: "video" | "audio" }
  | { type: "transition"; id: string }
  | null;

/** Valeur d'une propriété animée à `local` secondes (interpolation linéaire, affichage). */
export function animValue(
  anim: Animatable<number | null>,
  local: number,
  fallback: number,
): number {
  if (anim.type === "static") return anim.value ?? fallback;
  const keys = anim.value;
  const time = local * 705_600_000;
  const next = keys.findIndex((k) => k.time > time);
  if (next === -1) return keys[keys.length - 1]?.value ?? fallback;
  if (next === 0) return keys[0]?.value ?? fallback;
  const a = keys[next - 1];
  const b = keys[next];
  if (!a || !b) return fallback;
  const k = (time - a.time) / Math.max(1, b.time - a.time);
  return (a.value ?? fallback) + ((b.value ?? fallback) - (a.value ?? fallback)) * k;
}

export const volumeAt = (clip: Clip, local: number) => animValue(clip.props.volume_db, local, 0);

/** Contour des clips tout juste posés, pour le dessin. */
export function currentLanded() {
  const landed = landedStore.get();
  if (!landed) return null;
  return {
    isLanded: (clipId: string) => isLanded(landed, clipId),
    progress: landedProgress(performance.now() - landed.startedAt),
  };
}

/** Ressort en cours (suppression des silences), pour le dessin. */
export function currentSettle() {
  const settle = settleStore.get();
  if (!settle) return null;
  return {
    before: settle.before,
    progress: settleProgress(performance.now() - settle.startedAt, settle.durationMs),
  };
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Clip fictif pour l'aperçu d'un dépôt (fantôme dessiné à la place du futur clip). */
export function dropClip(media: string, start: number, duration: number): Clip {
  return {
    id: `__drop__${media}${start}`,
    source: { type: "media", id: media },
    link: null,
    timeline_start: start,
    source_in: 0,
    duration,
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  };
}

export function allEmpty(sequence: { tracks: { clips: unknown[] }[] }): boolean {
  return sequence.tracks.every((t) => t.clips.length === 0);
}

/**
 * Étiquette d'un clip texte (sa première ligne) (V3), d'un objet nul (0.5), d'une forme (0.6-B), d'une
 * caméra (0.6-C) ou d'un calque d'effets (0.6-F, suivi de ses effets).
 */
export function graphicLabel(clip: Clip): string {
  if (clip.source.type === "text") return clip.source.text.split("\n")[0] ?? "";
  if (clip.source.type === "null") return i18n.t("timeline.nullClip");
  // Groupe (0.6-G) : son nom et le nombre de ses éléments (lu dans la séquence active).
  if (clip.source.type === "group") {
    const name = i18n.t(clip.source.layout ? "timeline.autoLayoutClip" : "timeline.groupClip");
    const count = groupCount(activeSequence(projectStore.get().project), clip.id);
    return `${name} · ${i18n.t("group.children", { count })}`;
  }
  if (clip.source.type === "camera") return i18n.t("timeline.cameraClip");
  if (clip.source.type === "adjustment") {
    const names = (clip.props.effects ?? []).map((e) => tk(`effects.kinds.${e.kind}`));
    return [i18n.t("timeline.effectLayer"), names.join(", ")].filter(Boolean).join(" · ");
  }
  if (clip.source.type === "shape") return i18n.t(`shape.kinds.${clip.source.geometry.kind}`);
  return "";
}

/** Position montrée par la timeline : celle de la SÉQUENCE, même quand le moniteur source est ouvert. */
export function timelineHead(): number {
  const source = sourceStore.get();
  return source.media ? source.sequenceSeconds : playheadStore.get().seconds;
}

/** Décalage signé en timecode (« +00:00:00:12 », « −00:00:00:05 ») pour les étiquettes de geste. */
export function signedTimecode(seconds: number, fps: Rational): string {
  return `${seconds < 0 ? "−" : "+"}${formatTimecode(Math.abs(seconds), fps)}`;
}

/**
 * Clic sur l'icône de groupe d'un enfant (0.6-G), outil Sélection seulement : l'id du groupe à
 * sélectionner, `null` si le clic ne la vise pas (il suit alors son chemin habituel).
 */
export function groupIconPress(
  rows: Row[],
  view: View,
  x: number,
  y: number,
  tool: string,
): string | null {
  if (tool !== "select") return null;
  return hitGroupIcon(rows, view, x, y)?.group.id ?? null;
}

/** Infobulle de l'icône de groupe sous le pointeur (nom du groupe), sinon `null`. */
export function groupIconTip(rows: Row[], view: View, x: number, y: number): string | null {
  const hit = hitGroupIcon(rows, view, x, y);
  return hit ? i18n.t("timeline.groupIconTip", { name: graphicLabel(hit.group) }) : null;
}

/**
 * Code court de chaque piste (en-têtes des Pistes, Scène 0.6.1) : « V1 » est la piste vidéo du
 * bas (la plus proche du son), « A1 » la première piste audio. C'est l'ordre des noms donnés
 * par défaut (`AddTrack`) ; un nom choisi par l'utilisateur s'affiche à côté (« V1 Plateau »).
 */
export function trackCodes(tracks: readonly { id: string; kind: string }[]): Map<string, string> {
  const codes = new Map<string, string>();
  const video = tracks.filter((t) => t.kind !== "audio");
  for (const [i, t] of video.entries()) codes.set(t.id, `V${video.length - i}`);
  for (const [i, t] of tracks.filter((t) => t.kind === "audio").entries())
    codes.set(t.id, `A${i + 1}`);
  return codes;
}
