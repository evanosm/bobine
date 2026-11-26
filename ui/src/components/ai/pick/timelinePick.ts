import type { ContextRef, PropPath, Sequence } from "../../../bindings";
import { flicksToSeconds, secondsToFlicks } from "../../../time";
import {
  clipEnd,
  clipStart,
  hitClip,
  hitTransition,
  type Row,
  RULER_HEIGHT,
  rowAt,
  timeToX,
  transitionSpan,
  type View,
  xToTime,
} from "../../timeline/geometry";

/**
 * Ce qui est pointable sur la timeline en mode sélection (V2) : clip, piste, keyframe,
 * marqueur, plage de temps (glisser sur la règle). Géométrie pure, en pixels CSS relatifs au
 * canvas, la même que le dessin (`draw.ts`). Testé dans `timelinePick.test.ts`.
 */
export type Rect = { x: number; y: number; width: number; height: number };
export type LocalHit = { ref: ContextRef; rect: Rect };

export type TimelineScene = {
  sequence: Sequence | null;
  rows: Row[];
  view: View;
  /** Taille du canvas. */
  width: number;
  height: number;
};

/** Distance de prise d'un marqueur et d'un losange de keyframe, en pixels. */
const GRAB = 6;

/** Rectangle d'un clip à l'écran (mêmes marges que `draw.ts`). */
function clipRect(scene: TimelineScene, row: Row, start: number, end: number): Rect {
  return {
    x: timeToX(start, scene.view),
    y: RULER_HEIGHT + row.top - scene.view.scrollY + 2,
    width: Math.max(1, (end - start) * scene.view.pxPerSecond),
    height: row.height - 5,
  };
}

const PROPS: [PropPath, (c: Sequence["tracks"][number]["clips"][number]) => unknown][] = [
  ["volume_db", (c) => c.props.volume_db],
  ["opacity", (c) => c.props.opacity],
  ["position", (c) => c.props.transform.position],
  ["scale", (c) => c.props.transform.scale],
  ["rotation", (c) => c.props.transform.rotation],
];

/** Keyframes d'un clip : (propriété, temps relatif au clip en flicks). */
function keyframesOf(clip: Sequence["tracks"][number]["clips"][number]) {
  const keys: { prop: PropPath; time: number }[] = [];
  for (const [prop, read] of PROPS) {
    const anim = read(clip) as { type: string; value: { time: number }[] };
    if (anim.type === "keyframed") for (const k of anim.value) keys.push({ prop, time: k.time });
  }
  return keys;
}

/**
 * Élément sous (x, y). `dragFromX` : abscisse où un glisser a commencé sur la règle (plage).
 */
export function pickTimeline(
  scene: TimelineScene,
  x: number,
  y: number,
  dragFromX?: number,
): LocalHit | null {
  const { sequence, view } = scene;
  if (!sequence) return null;
  if (y < RULER_HEIGHT) {
    if (dragFromX !== undefined && Math.abs(x - dragFromX) >= 3) {
      const a = Math.max(0, xToTime(Math.min(x, dragFromX), view));
      const b = Math.max(0, xToTime(Math.max(x, dragFromX), view));
      return {
        ref: { kind: "range", start: secondsToFlicks(a), end: secondsToFlicks(b) },
        rect: {
          x: timeToX(a, view),
          y: 0,
          width: (b - a) * view.pxPerSecond,
          height: scene.height,
        },
      };
    }
    const marker = sequence.markers.find(
      (m) => Math.abs(timeToX(flicksToSeconds(m.time), view) - x) <= GRAB,
    );
    if (marker) {
      const mx = timeToX(flicksToSeconds(marker.time), view);
      const w = Math.max(2, flicksToSeconds(marker.duration) * view.pxPerSecond);
      return {
        ref: { kind: "marker", marker: marker.id },
        rect: { x: mx - 1, y: 0, width: w, height: RULER_HEIGHT },
      };
    }
    return null;
  }
  const trackY = y - RULER_HEIGHT + view.scrollY;
  const row = rowAt(scene.rows, trackY);
  if (!row) return null;
  // Les losanges d'abord : ils sont dessinés par-dessus le clip, en bas.
  for (const clip of row.track.clips) {
    const rect = clipRect(scene, row, clipStart(clip), clipEnd(clip));
    const ky = rect.y + rect.height - 6;
    if (Math.abs(y - ky) > GRAB) continue;
    for (const key of keyframesOf(clip)) {
      const kx = rect.x + flicksToSeconds(key.time) * view.pxPerSecond;
      if (Math.abs(x - kx) <= GRAB) {
        return {
          ref: { kind: "keyframe", clip: clip.id, prop: key.prop, time: key.time },
          rect: { x: kx - 5, y: ky - 5, width: 10, height: 10 },
        };
      }
    }
  }
  // Transition sur une coupe (V4) : dessinée par-dessus les deux clips.
  const transition = hitTransition(scene.rows, view, x, trackY);
  if (transition) {
    const rect = transitionRect(scene, transition.id);
    if (rect) return { ref: { kind: "transition", transition: transition.id }, rect };
  }
  // Corps ou bord : c'est le clip (le mode sélection ne trimme pas).
  const hit = hitClip(scene.rows, view, x, trackY);
  if (hit) {
    return {
      ref: { kind: "clip", clip: hit.clip.id },
      rect: clipRect(scene, row, clipStart(hit.clip), clipEnd(hit.clip)),
    };
  }
  // Ailleurs sur la ligne : la piste entière.
  return {
    ref: { kind: "track", track: row.track.id },
    rect: {
      x: 0,
      y: RULER_HEIGHT + row.top - view.scrollY,
      width: scene.width,
      height: row.height,
    },
  };
}

/** Rectangle d'une référence sur la timeline (survol d'une puce, curseur de l'agent). */
export function timelineRectOf(scene: TimelineScene, ref: ContextRef): Rect | null {
  const { sequence, view } = scene;
  if (!sequence) return null;
  const findClip = (id: string) => {
    for (const row of scene.rows) {
      const clip = row.track.clips.find((c) => c.id === id);
      if (clip) return { row, clip };
    }
    return null;
  };
  switch (ref.kind) {
    case "clip": {
      const found = findClip(ref.clip);
      return found ? clipRect(scene, found.row, clipStart(found.clip), clipEnd(found.clip)) : null;
    }
    case "keyframe": {
      const found = findClip(ref.clip);
      if (!found) return null;
      const rect = clipRect(scene, found.row, clipStart(found.clip), clipEnd(found.clip));
      const kx = rect.x + flicksToSeconds(ref.time) * view.pxPerSecond;
      return { x: kx - 5, y: rect.y + rect.height - 11, width: 10, height: 10 };
    }
    case "track": {
      const row = scene.rows.find((r) => r.track.id === ref.track);
      return row
        ? { x: 0, y: RULER_HEIGHT + row.top - view.scrollY, width: scene.width, height: row.height }
        : null;
    }
    case "marker": {
      const marker = sequence.markers.find((m) => m.id === ref.marker);
      if (!marker) return null;
      const w = Math.max(2, flicksToSeconds(marker.duration) * view.pxPerSecond);
      return {
        x: timeToX(flicksToSeconds(marker.time), view) - 1,
        y: 0,
        width: w,
        height: RULER_HEIGHT,
      };
    }
    case "range": {
      const a = flicksToSeconds(ref.start);
      const b = flicksToSeconds(ref.end);
      return {
        x: timeToX(a, view),
        y: 0,
        width: Math.max(2, (b - a) * view.pxPerSecond),
        height: scene.height,
      };
    }
    case "transition":
      return transitionRect(scene, ref.transition);
    default:
      return null;
  }
}

/** Rectangle d'une transition (V4), comme `drawTransitions` de `draw.ts`. */
function transitionRect(scene: TimelineScene, id: string): Rect | null {
  for (const row of scene.rows) {
    const transition = (row.track.transitions ?? []).find((t) => t.id === id);
    if (!transition) continue;
    const span = transitionSpan(row.track, transition);
    if (!span) return null;
    const x0 = timeToX(span.start, scene.view);
    const x1 = Math.max(x0 + 8, timeToX(span.end, scene.view));
    return {
      x: x0,
      y: RULER_HEIGHT + row.top - scene.view.scrollY + row.height * 0.28,
      width: x1 - x0,
      height: row.height * 0.44,
    };
  }
  return null;
}
