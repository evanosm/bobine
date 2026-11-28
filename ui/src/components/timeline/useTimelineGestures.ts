import type {
  Dispatch,
  MouseEvent,
  MutableRefObject,
  PointerEvent,
  RefObject,
  SetStateAction,
} from "react";
import type {
  Clip,
  ContextRef,
  KeyframeRef,
  Marker,
  MediaKind,
  Rational,
  Sequence,
} from "../../bindings";
import { snapFeedback } from "../../lib/haptics";
import { newId } from "../../lib/store";
import { animatedProps, keysOf } from "../../project/animation";
import { isGraphic, mediaOf } from "../../project/clipSource";
import { fadeSeconds } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import { gapAt } from "../../project/editing";
import {
  keyframeSelectionStore,
  moveKeyframes,
  refKey,
  scaleKeyframes,
  selectKeyframes,
  toggleKeyframe,
} from "../../project/keyframes";
import { linkGroup, onePerLinkGroup } from "../../project/placement";
import { seekTo } from "../../project/playhead";
import { sameProp } from "../../project/props";
import { setFade } from "../../project/retouch";
import { closeSource } from "../../project/source";
import { projectStore } from "../../project/useProject";
import {
  type Selection,
  selectClips,
  selectGap,
  selectionStore,
  selectMarker,
  selectTransition,
} from "../../state/selection";
import { flicksToSeconds, frameSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { pickTimeline } from "../ai/pick/timelinePick";
import { previewDrag } from "./dragPreview";
import { EMPTY_OVERLAY, type Ghost, type Overlay, REFUSE_MS } from "./draw";
import { selectQuietly, setFolderOpen } from "./folders";
import {
  clipEnd,
  clipStart,
  edgeScrollSpeed,
  editPointAt,
  hitChevron,
  hitClip,
  hitFadeHandle,
  hitLane,
  hitMiniBar,
  hitTransition,
  hitTransitionEdge,
  hitVolumeLine,
  type KeyAt,
  LANE_HEIGHT,
  laneMarkerAt,
  markerAnchor,
  ROLL_GRAB,
  type Row,
  RULER_HEIGHT,
  rowAt,
  snapOffset,
  snapTargets,
  timeToX,
  type View,
  xToTime,
} from "./geometry";
import type { MediaSeconds } from "./gestureBounds";
import { blockEdgeAt, boundedRatio, keyBlock } from "./keyScale";
import { markLanded } from "./landed";
import {
  type Drag,
  groupIconPress,
  groupIconTip,
  type MenuTarget,
  timelineHead,
  volumeAt,
} from "./timelineModel";
import { startTransitionEdge, transitionEdgeCommands } from "./transitionEdge";
import { setView, type Tool, timelineStore, toggleExpanded } from "./viewState";

/** Dernier état connu du panneau, lu par les gestionnaires (sans recréer les callbacks). */
export type TimelineLatest = {
  sequence: Sequence | null;
  rows: Row[];
  view: View;
  selection: Selection;
  snapping: boolean;
  tool: Tool;
  media: Map<string, { name: string; kind: MediaKind }>;
  size: { width: number; height: number };
  proposal: { cuts: { start: number; end: number }[]; changed: ReadonlySet<string> } | null;
  showOpacity: boolean;
  expanded: ReadonlySet<string>;
  keySelection: KeyframeRef[];
};

/** Ce que les gestes partagent avec le panneau : refs, dessin et états des menus. */
export type GestureContext = {
  latest: MutableRefObject<TimelineLatest>;
  drag: MutableRefObject<Drag | null>;
  overlay: MutableRefObject<Overlay>;
  canvasRef: RefObject<HTMLCanvasElement | null>;
  requestDraw: () => void;
  fps: Rational;
  setEasingAt: Dispatch<SetStateAction<{ x: number; y: number } | null>>;
  setRenaming: Dispatch<SetStateAction<{ id: string; x: number; label: string } | null>>;
  setContextRef: Dispatch<SetStateAction<ContextRef | null>>;
  setMenuTarget: Dispatch<SetStateAction<MenuTarget>>;
  setSplitAt: Dispatch<SetStateAction<{ clip: string; seconds: number } | null>>;
};

/** Défilement aux bords pendant qu'on glisse la tête de lecture (un seul geste à la fois). */
const edgeScroll: { x: number | null; frame: number | null } = { x: null, frame: null };

function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Dernière cible d'aimantation : le trackpad ne répond qu'en arrivant sur une nouvelle cible. */
let lastSnapTarget: number | null = null;

/** Retour haptique (refonte, lot 6) à l'entrée dans une aimantation, pas à chaque image du glisser. */
export function snapFeedbackOn(target: number | null) {
  if (target !== null && target !== lastSnapTarget) snapFeedback();
  lastSnapTarget = target;
}

/**
 * Gestes de la souris sur la zone des clips (knowledge/04) : outils Sélection (V), Lame (B),
 * Roll (R), Slip (Y), Slide (U) ; trim par les bords (Ctrl/Cmd = ripple) ; fondus et volume
 * (V4) ; keyframes (V5) ; marqueurs sur la règle ; clic droit. Les fonctions sont recréées à
 * chaque rendu et lisent l'état courant par `latest`.
 */
export function useTimelineGestures(ctx: GestureContext) {
  const {
    latest,
    drag,
    overlay,
    canvasRef,
    requestDraw,
    fps,
    setEasingAt,
    setRenaming,
    setContextRef,
    setMenuTarget,
    setSplitAt,
  } = ctx;

  const point = (e: { clientX: number; clientY: number }) => {
    const rect = canvasRef.current?.getBoundingClientRect();
    return { x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) };
  };
  const trackY = (y: number) => y - RULER_HEIGHT + latest.current.view.scrollY;

  const snap = (times: number[], exclude: ReadonlySet<string>) => {
    const l = latest.current;
    if (!l.snapping) return null;
    const hit = snapOffset(times, snapTargets(l.sequence, timelineHead(), exclude), l.view);
    snapFeedbackOn(hit?.target ?? null);
    return hit;
  };

  const markerAt = (x: number) => {
    const l = latest.current;
    return (
      l.sequence?.markers.find(
        (m) =>
          markerAnchor(m).kind === "sequence" &&
          Math.abs(timeToX(flicksToSeconds(m.time), l.view) - x) <= 6,
      ) ?? null
    );
  };

  const startMarkerDrag = (marker: Marker, x: number) => {
    selectMarker(marker.id);
    const origin = flicksToSeconds(marker.time);
    drag.current = { kind: "marker", id: marker.id, startX: x, origin, time: origin, moved: false };
  };

  const groupOf = (clipId: string) => {
    const seq = latest.current.sequence;
    return seq ? linkGroup(seq, clipId) : [clipId];
  };

  const onPointerDown = (e: PointerEvent<HTMLCanvasElement>) => {
    // Toucher la zone de montage pendant le dérush ramène le viewer sur la séquence (V1) ;
    // zoom, outils, en-têtes et défilement ne le ferment pas.
    closeSource();
    if (e.button !== 0) return;
    const l = latest.current;
    const { x, y } = point(e);
    e.currentTarget.setPointerCapture(e.pointerId);

    if (y < RULER_HEIGHT) {
      const marker = markerAt(x);
      if (marker) {
        startMarkerDrag(marker, x);
        return;
      }
      drag.current = { kind: "scrub" };
      seekTo(Math.max(0, xToTime(x, l.view)));
      return;
    }

    const ty = trackY(y);
    // Fanion d'un marqueur de piste ou de clip, en haut de la piste : avant le clip dessous.
    const laneMarker = l.tool === "select" ? laneMarkerAt(l.sequence, l.rows, l.view, x, ty) : null;
    if (laneMarker) {
      startMarkerDrag(laneMarker, x);
      return;
    }
    // Icône de groupe d'un enfant (0.6-G) : sélectionne le groupe, avant le clip dessous.
    const groupId = groupIconPress(l.rows, l.view, x, ty, l.tool);
    if (groupId) {
      selectClips([groupId]);
      return;
    }
    const hit = hitClip(l.rows, l.view, x, ty);

    // V5 : chevron d'un clip animé, puis les lignes de propriétés dépliées.
    if (l.tool === "select") {
      const chevron = hitChevron(l.rows, l.view, x, ty);
      if (chevron) {
        toggleExpanded([chevron.id]);
        return;
      }
      const lane = hitLane(l.rows, l.view, x, ty, l.expanded);
      if (lane) {
        onLaneDown(e, lane, x, y);
        return;
      }
    }

    // V4 (outil Sélection) : poignées de fondu, transitions, ligne de volume, avant le clip.
    if (l.tool === "select" && !e.shiftKey) {
      const fadeHit = hitFadeHandle(l.rows, l.view, x, ty);
      if (fadeHit && !fadeHit.row.track.locked) {
        selectClips(e.altKey ? [fadeHit.clip.id] : groupOf(fadeHit.clip.id));
        const { fadeIn, fadeOut } = fadeSeconds(fadeHit.clip);
        drag.current = {
          kind: "fade",
          clip: fadeHit.clip,
          edge: fadeHit.edge,
          startX: x,
          seconds: fadeHit.edge === "in" ? fadeIn : fadeOut,
          moved: false,
        };
        return;
      }
      // Bord d'une transition : la glisser règle sa durée (US-3.8), avant le corps.
      const edgeHit = hitTransitionEdge(l.rows, l.view, x, ty);
      const edgeDrag = edgeHit
        ? startTransitionEdge(edgeHit.row.track, edgeHit.id, edgeHit.edge, x)
        : null;
      if (edgeHit && edgeDrag) {
        selectTransition(edgeHit.id);
        drag.current = edgeDrag;
        return;
      }
      const transitionHit = hitTransition(l.rows, l.view, x, ty);
      if (transitionHit) {
        selectTransition(transitionHit.id);
        return;
      }
      const volumeHit = hitVolumeLine(l.rows, l.view, x, ty, volumeAt);
      if (volumeHit && !volumeHit.row.track.locked) {
        if (e.altKey) {
          // Alt-clic : un keyframe de volume à cet instant, à la valeur de la ligne.
          const at = snapToFrame(volumeHit.local, l.sequence?.fps ?? fps);
          void run("history.volumeKeyframe", [
            {
              type: "SetKeyframe",
              clip: volumeHit.clip.id,
              prop: "volume_db",
              time: secondsToFlicks(at),
              value: Math.round(volumeHit.db * 10) / 10,
              easing: null,
            },
          ]);
          return;
        }
        selectClips(groupOf(volumeHit.clip.id));
        drag.current = {
          kind: "volume",
          clip: volumeHit.clip,
          startY: y,
          deltaDb: 0,
          moved: false,
        };
        return;
      }
    }

    if (l.tool === "blade") {
      if (hit && !hit.row.track.locked) {
        const time = bladeTime(x);
        void run("history.cut", [
          { type: "SplitClip", clip: hit.clip.id, at: secondsToFlicks(time), new_id: newId() },
        ]);
      }
      return;
    }
    if (l.tool === "roll") {
      const row = rowAt(l.rows, ty);
      const point = row && !row.track.locked ? editPointAt(row, l.view, x) : null;
      if (point)
        drag.current = { kind: "roll", left: point.left, right: point.right, startX: x, delta: 0 };
      return;
    }
    // Outil Sélection pile sur la coupe entre deux clips collés : roll (audit P2-3). Un peu à
    // l'intérieur d'un clip, son bord se rogne comme avant.
    if (l.tool === "select" && !e.shiftKey && !e.altKey) {
      const row = rowAt(l.rows, ty);
      const cut = row && !row.track.locked ? editPointAt(row, l.view, x, ROLL_GRAB) : null;
      if (cut) {
        drag.current = { kind: "roll", left: cut.left, right: cut.right, startX: x, delta: 0 };
        return;
      }
    }
    if (hit && !hit.row.track.locked && (l.tool === "slip" || l.tool === "slide")) {
      selectClips(groupOf(hit.clip.id));
      drag.current = { kind: l.tool, clip: hit.clip, startX: x, delta: 0 };
      return;
    }

    if (!hit) {
      const base = e.shiftKey ? l.selection.clips : [];
      if (l.keySelection.length > 0) selectKeyframes([]);
      if (!e.shiftKey) selectClips([]);
      selectMarker(null);
      // Clic dans un espace vide avant un clip : il se sélectionne, Suppr le referme.
      const row = rowAt(l.rows, ty);
      if (!e.shiftKey && l.tool === "select" && row && !row.track.locked) {
        const at = secondsToFlicks(Math.max(0, xToTime(x, l.view)));
        selectGap(gapAt(row.track, at));
      }
      drag.current = { kind: "marquee", x0: x, y0: y, base };
      return;
    }

    // Retour aux clips : la sélection de keyframes (V5) ne doit plus capter Alt+flèches.
    if (l.keySelection.length > 0) selectKeyframes([]);
    // Sélection : le groupe lié entier, sauf Alt (un seul clip) ; Maj/Ctrl ajoute ou retire.
    const members = e.altKey ? [hit.clip.id] : groupOf(hit.clip.id);
    let selected = l.selection.clips;
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      const already = members.every((id) => selected.includes(id));
      selected = already
        ? selected.filter((id) => !members.includes(id))
        : [...selected, ...members];
    } else if (!selected.includes(hit.clip.id)) {
      selected = members;
    }
    selectClips(selected);

    // Mini-barre d'un dossier replié (0.6.1) : un clic choisit cet enfant, un glisser déplace
    // le groupe (et ses enfants) comme d'habitude.
    const mini =
      l.tool === "select" && hit.zone === "body" && !(e.shiftKey || e.ctrlKey || e.metaKey)
        ? hitMiniBar(l.rows, l.view, x, ty)
        : null;
    if (mini && hit.row.track.locked) {
      selectQuietly([mini.clip.id]);
      selectClips([mini.clip.id]);
      return;
    }
    if (hit.row.track.locked) return;
    if (hit.zone === "body") {
      drag.current = {
        kind: "move",
        anchor: hit.clip,
        anchorRow: hit.row,
        ids: selected,
        startX: x,
        delta: 0,
        targetRow: null,
        moved: false,
        collapse:
          !(e.shiftKey || e.ctrlKey || e.metaKey) && selected.length > members.length
            ? members
            : null,
        mini: mini?.clip.id ?? null,
      };
    } else {
      drag.current = {
        kind: "trim",
        clip: hit.clip,
        edge: hit.zone,
        ripple: e.ctrlKey || e.metaKey,
        startX: x,
        delta: 0,
        moved: false,
      };
    }
  };

  /** Étirement du bloc de keyframes `refs` par son bord `edge` (l'autre bord reste en place). */
  const startKeyScale = (refs: KeyframeRef[], edge: "first" | "last", x: number) => {
    const block = keyBlock(latest.current.sequence, refs);
    if (!block) return;
    const [pivot, grabbed] =
      edge === "first" ? [block.last, block.first] : [block.first, block.last];
    drag.current = {
      kind: "keyScale",
      refs,
      pivot: flicksToSeconds(pivot),
      edge: flicksToSeconds(grabbed),
      pivotFlicks: pivot,
      span: grabbed - pivot,
      startX: x,
      factor: 1,
      bounds: [0, Number.POSITIVE_INFINITY],
      moved: false,
    };
  };

  /**
   * Poignée de bord du bloc choisi sous `x`, dans une ligne qui porte une keyframe choisie
   * (0.6-A : `[` et `]` dessinés de part et d'autre des keyframes extrêmes).
   */
  const blockEdgeIn = (
    lane: { row: { track: { clips: { id: string }[] } }; prop: KeyframeRef["prop"] },
    x: number,
  ): "first" | "last" | null => {
    const l = latest.current;
    const block = keyBlock(l.sequence, l.keySelection);
    if (!block) return null;
    const ids = new Set(lane.row.track.clips.map((c) => c.id));
    const inLane = l.keySelection.some((r) => ids.has(r.clip) && sameProp(r.prop, lane.prop));
    if (!inLane) return null;
    return blockEdgeAt(
      timeToX(flicksToSeconds(block.first), l.view),
      timeToX(flicksToSeconds(block.last), l.view),
      x,
    );
  };

  /** Clic dans une ligne de propriété (V5) : keyframe, segment, ou rectangle de sélection. */
  const onLaneDown = (
    e: PointerEvent<HTMLCanvasElement>,
    hit: NonNullable<ReturnType<typeof hitLane>>,
    x: number,
    y: number,
  ) => {
    const l = latest.current;
    const toggle = e.shiftKey || e.ctrlKey || e.metaKey;
    const refOf = (k: KeyAt): KeyframeRef => ({ clip: k.clip.id, prop: k.prop, time: k.time });
    // Popover sous la ligne : il ne cache pas le point cliqué.
    const below = { x, y: RULER_HEIGHT + hit.lane.top - l.view.scrollY + LANE_HEIGHT };
    // Poignée de bord du bloc choisi (0.6-A) : étirer sans modificateur.
    const edge = !toggle ? blockEdgeIn(hit.lane, x) : null;
    if (edge) {
      startKeyScale(l.keySelection, edge, x);
      return;
    }
    if (hit.key) {
      const ref = refOf(hit.key);
      const key = refKey(ref);
      let refs = l.keySelection;
      if (toggle) {
        toggleKeyframe(ref);
        refs = keyframeSelectionStore.get();
      } else if (!refs.some((r) => refKey(r) === key)) {
        refs = [ref];
        selectKeyframes(refs);
      }
      if (!refs.some((r) => refKey(r) === key)) return; // retirée par Maj+clic
      // Alt sur un bord de la sélection : étirer ou resserrer le groupe autour de l'autre bord.
      const block = keyBlock(l.sequence, refs);
      const at = hit.key.clip.timeline_start + hit.key.time;
      if (e.altKey && block && (at === block.first || at === block.last)) {
        startKeyScale(refs, at === block.first ? "first" : "last", x);
        return;
      }
      drag.current = {
        kind: "keys",
        refs,
        startX: x,
        delta: 0,
        moved: false,
        popover: toggle ? null : below,
      };
      return;
    }
    if (hit.segment) {
      const ref = refOf(hit.segment);
      if (toggle) toggleKeyframe(ref);
      else selectKeyframes([ref]);
      drag.current = toggle ? null : { kind: "segment", at: below };
      return;
    }
    const base = toggle ? l.keySelection : [];
    if (!toggle) selectKeyframes([]);
    drag.current = { kind: "keyMarquee", x0: x, y0: y, base };
  };

  /** Keyframes glissées (V5) : décalage borné au clip, magnétisme, multiple d'une image. */
  const keysDelta = (refs: KeyframeRef[], wanted: number, noSnap: boolean) => {
    const l = latest.current;
    const clips = l.sequence?.tracks.flatMap((t) => t.clips) ?? [];
    const clipOf = (id: string) => clips.find((c) => c.id === id);
    let low = Number.NEGATIVE_INFINITY;
    let high = Number.POSITIVE_INFINITY;
    for (const r of refs) {
      const clip = clipOf(r.clip);
      if (!clip) continue;
      low = Math.max(low, -flicksToSeconds(r.time));
      high = Math.min(high, flicksToSeconds(clip.duration - r.time));
    }
    const absolute = (r: KeyframeRef) =>
      flicksToSeconds((clipOf(r.clip)?.timeline_start ?? 0) + r.time);
    let delta = wanted;
    let snapAt: number | null = null;
    if (!noSnap && l.snapping) {
      // Cibles : tête de lecture, bords des clips, marqueurs et les AUTRES keyframes.
      const moving = new Set(refs.map(refKey));
      const others = clips
        .filter((c) => l.expanded.has(c.id))
        .flatMap((c) =>
          animatedProps(c).flatMap((prop) =>
            keysOf(c, prop)
              .filter((k) => !moving.has(refKey({ clip: c.id, prop, time: k.time })))
              .map((k) => flicksToSeconds(c.timeline_start + k.time)),
          ),
        );
      const s = snapOffset(
        refs.map((r) => absolute(r) + delta),
        [...snapTargets(l.sequence, timelineHead(), new Set()), ...others],
        l.view,
      );
      if (s) {
        delta += s.offset;
        snapAt = s.target;
      }
      snapFeedbackOn(snapAt);
    }
    const fpsNow = l.sequence?.fps ?? fps;
    delta = snapToFrame(Math.min(high, Math.max(low, delta)), fpsNow);
    // Un arrondi à l'image peut repasser une borne : on reste dans le clip.
    const frame = frameSeconds(fpsNow);
    while (delta > high + 1e-9) delta -= frame;
    while (delta < low - 1e-9) delta += frame;
    return { delta, snapAt };
  };

  /** Instant de coupe de la lame : frame entière, attirée par la tête de lecture. */
  const bladeTime = (x: number) => {
    const l = latest.current;
    let time = xToTime(x, l.view);
    const s = snap([time], new Set());
    if (s) time += s.offset;
    return snapToFrame(time, l.sequence?.fps ?? fps);
  };

  /** Tête de lecture glissée près d'un bord : la vue défile et la tête suit, tant qu'on y reste. */
  const scrubTick = () => {
    edgeScroll.frame = null;
    if (drag.current?.kind !== "scrub" || edgeScroll.x === null) return;
    const width = latest.current.size.width;
    const speed = edgeScrollSpeed(edgeScroll.x, width);
    if (speed === 0) return;
    setView((v) => ({ ...v, scrollX: Math.max(0, v.scrollX + speed / v.pxPerSecond) }));
    const inside = Math.min(width, Math.max(0, edgeScroll.x));
    seekTo(Math.max(0, xToTime(inside, timelineStore.get().view)));
    edgeScroll.frame = requestAnimationFrame(scrubTick);
  };

  const onPointerMove = (e: PointerEvent<HTMLCanvasElement>) => {
    const { x, y } = point(e);
    const d = drag.current;
    const canvas = canvasRef.current;
    if (!d) {
      updateHover(x, y, canvas);
      return;
    }
    if (d.kind === "scrub") {
      edgeScroll.x = x;
      if (edgeScroll.frame === null) edgeScroll.frame = requestAnimationFrame(scrubTick);
    }
    const redraw = previewDrag(d, x, y, e, {
      latest,
      overlay,
      fps,
      trackY,
      snap,
      ghost,
      findClip,
      groupOf,
      keysDelta,
      mediaSeconds,
    });
    if (!redraw) return;
    requestDraw();
    // Refus tout juste survenu : le petit « non » de l'étiquette se joue sur quelques images.
    const refused = overlay.current.refusedAt;
    if (refused != null && performance.now() - refused < 20 && !reducedMotion()) {
      const tick = () => {
        requestDraw();
        if (overlay.current.refusedAt === refused && performance.now() - refused < REFUSE_MS)
          requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    }
  };

  /** Durée du média d'un clip (bornes des gestes) ; `null` pour une image, un texte, une forme. */
  const mediaSeconds: MediaSeconds = (c) => {
    const asset = projectStore.get().project?.media.find((m) => m.id === mediaOf(c));
    if (!asset?.info || asset.info.kind === "image" || isGraphic(c)) return null;
    return flicksToSeconds(asset.info.duration);
  };

  const findClip = (id: string): [Clip, Row] | null => {
    for (const row of latest.current.rows) {
      const clip = row.track.clips.find((c) => c.id === id);
      if (clip) return [clip, row];
    }
    return null;
  };

  const ghost = (clip: Clip, row: Row, start: number, end: number, sourceIn: number): Ghost => ({
    clip,
    row,
    start,
    end,
    sourceIn,
  });

  /** Coupe entre deux clips collés, pile sous le pointeur (roll à l'outil Sélection). */
  const rollCut = (ty: number, x: number) => {
    const l = latest.current;
    const row = rowAt(l.rows, ty);
    if (!row || row.track.locked) return null;
    const cut = editPointAt(row, l.view, x, ROLL_GRAB);
    return cut ? { ...cut, trackId: row.track.id } : null;
  };

  const updateHover = (x: number, y: number, canvas: HTMLCanvasElement | null) => {
    const l = latest.current;
    if (!canvas) return;
    let cursor = "default";
    let hoverEdge: Overlay["hoverEdge"] = null;
    let hoverFade: Overlay["hoverFade"] = null;
    let bladeAt: number | null = null;
    let hoverCut: Overlay["hoverCut"] = null;
    let hoverTransition: string | null = null;
    let groupTip: string | null = null;
    if (y < RULER_HEIGHT) {
      cursor = markerAt(x) ? "grab" : "text";
    } else if (l.tool === "select" && laneMarkerAt(l.sequence, l.rows, l.view, x, trackY(y))) {
      cursor = "grab";
    } else {
      const ty = trackY(y);
      const hit = hitClip(l.rows, l.view, x, ty);
      const fadeHit = l.tool === "select" ? hitFadeHandle(l.rows, l.view, x, ty) : null;
      const lane = l.tool === "select" ? hitLane(l.rows, l.view, x, ty, l.expanded) : null;
      const cutHere = l.tool === "select" ? rollCut(ty, x) : null;
      const edgeHit = l.tool === "select" ? hitTransitionEdge(l.rows, l.view, x, ty) : null;
      groupTip = l.tool === "select" ? groupIconTip(l.rows, l.view, x, ty) : null;
      if (groupTip) {
        cursor = "pointer";
      } else if (l.tool === "select" && hitChevron(l.rows, l.view, x, ty)) {
        cursor = "pointer";
      } else if (lane && blockEdgeIn(lane.lane, x)) {
        cursor = "ew-resize";
      } else if (lane?.key) {
        cursor = "grab";
      } else if (lane?.segment) {
        cursor = "pointer";
      } else if (lane) {
        cursor = "default";
      } else if (fadeHit && !fadeHit.row.track.locked) {
        cursor = "ew-resize";
        hoverFade = { clipId: fadeHit.clip.id, edge: fadeHit.edge };
      } else if (edgeHit) {
        cursor = "ew-resize";
        hoverTransition = edgeHit.id;
      } else if (l.tool === "select" && hitTransition(l.rows, l.view, x, ty)) {
        cursor = "pointer";
      } else if (l.tool === "select" && hitVolumeLine(l.rows, l.view, x, ty, volumeAt)) {
        cursor = "ns-resize";
      } else if (l.tool === "blade") {
        cursor = hit ? "crosshair" : "default";
        if (hit) bladeAt = bladeTime(x);
      } else if (l.tool === "roll") {
        const row = rowAt(l.rows, ty);
        cursor = row && editPointAt(row, l.view, x) ? "col-resize" : "default";
      } else if (l.tool === "slip" || l.tool === "slide") {
        cursor = hit ? "ew-resize" : "default";
      } else if (cutHere) {
        cursor = "col-resize";
        hoverCut = { trackId: cutHere.trackId, at: clipEnd(cutHere.left) };
      } else if (hit && hit.zone !== "body" && !hit.row.track.locked) {
        cursor = "ew-resize";
        hoverEdge = { clipId: hit.clip.id, zone: hit.zone };
      }
    }
    canvas.style.cursor = cursor;
    // Infobulle native du canvas : le nom du groupe sur son icône (0.6-G).
    if (canvas.title !== (groupTip ?? "")) canvas.title = groupTip ?? "";
    const previous = overlay.current;
    // Le survol d'un clip montre ses poignées de fondu (V4).
    let hoverClip: string | null = null;
    if (l.tool === "select" && y >= RULER_HEIGHT) {
      const hit = hitClip(l.rows, l.view, x, trackY(y));
      if (hit) hoverClip = hit.clip.id;
    }
    if (
      previous.hoverEdge?.clipId !== hoverEdge?.clipId ||
      previous.hoverEdge?.zone !== hoverEdge?.zone ||
      previous.hoverFade?.clipId !== hoverFade?.clipId ||
      previous.hoverFade?.edge !== hoverFade?.edge ||
      previous.hoverClip !== hoverClip ||
      previous.bladeAt !== bladeAt ||
      previous.hoverCut?.trackId !== hoverCut?.trackId ||
      previous.hoverCut?.at !== hoverCut?.at ||
      previous.hoverTransition !== hoverTransition
    ) {
      overlay.current = {
        ...EMPTY_OVERLAY,
        hoverEdge,
        hoverFade,
        hoverClip,
        bladeAt,
        hoverCut,
        hoverTransition,
      };
      requestDraw();
    }
  };

  const onPointerUp = () => {
    const d = drag.current;
    drag.current = null;
    if (edgeScroll.frame !== null) cancelAnimationFrame(edgeScroll.frame);
    edgeScroll.frame = null;
    edgeScroll.x = null;
    overlay.current = EMPTY_OVERLAY;
    requestDraw();
    if (!d) return;
    const seq = latest.current.sequence;
    if (!seq) return;
    const toFlicks = (seconds: number) => secondsToFlicks(seconds);
    switch (d.kind) {
      case "marker":
        if (d.moved)
          void run("history.moveMarker", [
            {
              type: "UpdateMarker",
              id: d.id,
              time: toFlicks(d.time),
              duration: null,
              label: null,
              color: null,
              resolved: null,
            },
          ]);
        break;
      case "move": {
        if (!d.moved && d.collapse) selectClips(d.collapse);
        if (!d.moved && d.mini) {
          selectQuietly([d.mini]);
          selectClips([d.mini]);
        }
        if (!d.moved || d.blocked || (Math.abs(d.delta) < 1e-6 && !d.targetRow)) return;
        const commands = onePerLinkGroup(seq, d.ids).flatMap((id) => {
          const found = findClip(id);
          if (!found) return [];
          const [clip] = found;
          const track =
            id === d.anchor.id && d.targetRow && d.targetRow.track.id !== d.anchorRow.track.id
              ? d.targetRow.track.id
              : null;
          return [
            {
              type: "MoveClip" as const,
              clip: id,
              track,
              at: Math.max(0, clip.timeline_start + toFlicks(d.delta)),
            },
          ];
        });
        void run("history.move", commands).then((ok) => {
          if (ok) markLanded(d.ids);
        });
        break;
      }
      case "trim":
        if (d.moved && Math.abs(d.delta) > 1e-6) {
          void run(d.ripple ? "history.rippleTrim" : "history.trim", [
            {
              type: "TrimClip",
              clip: d.clip.id,
              edge: d.edge,
              delta: toFlicks(d.delta),
              ripple: d.ripple,
            },
          ]);
        }
        break;
      case "roll":
        if (Math.abs(d.delta) > 1e-6)
          void run("history.roll", [
            { type: "RollEdit", clip: d.left.id, delta: toFlicks(d.delta) },
          ]);
        break;
      case "slip":
        if (Math.abs(d.delta) > 1e-6)
          void run("history.slip", [
            { type: "SlipClip", clip: d.clip.id, delta: toFlicks(d.delta) },
          ]);
        break;
      case "slide":
        if (Math.abs(d.delta) > 1e-6)
          void run("history.slide", [
            { type: "SlideClip", clip: d.clip.id, delta: toFlicks(d.delta) },
          ]);
        break;
      case "fade":
        if (d.moved) void setFade([d.clip.id], d.edge, d.seconds);
        break;
      case "transitionEdge":
        void run("history.transitionParams", transitionEdgeCommands(d));
        break;
      case "keys":
        if (d.moved && Math.abs(d.delta) > 1e-9) void moveKeyframes(d.refs, toFlicks(d.delta));
        else if (!d.moved && d.popover) setEasingAt(d.popover);
        break;
      case "keyScale": {
        if (!d.moved || Math.abs(d.factor - 1) < 1e-3) break;
        // Rapport en images entières quand le bloc en est fait (le bord retombe sur une image),
        // ramené dans les bornes qui gardent chaque keyframe dans son clip.
        const frame = secondsToFlicks(frameSeconds(latest.current.sequence?.fps ?? fps));
        const ratio = boundedRatio(d.span, d.factor, d.bounds, frame);
        if (ratio) void scaleKeyframes(d.refs, d.pivotFlicks, ratio.num, ratio.den);
        break;
      }
      case "segment":
        setEasingAt(d.at);
        break;
      case "volume": {
        if (!d.moved || Math.abs(d.deltaDb) < 0.05) break;
        const anim = d.clip.props.volume_db;
        const clampDb = (v: number) => Math.min(12, Math.max(-60, Math.round(v * 10) / 10));
        // Volume animé : tous ses keyframes bougent ensemble (une transaction).
        const list =
          anim.type === "static"
            ? [
                {
                  type: "SetClipProp" as const,
                  clip: d.clip.id,
                  prop: "volume_db" as const,
                  value: clampDb((anim.value ?? 0) + d.deltaDb),
                },
              ]
            : anim.value.map((key) => ({
                type: "SetKeyframe" as const,
                clip: d.clip.id,
                prop: "volume_db" as const,
                time: key.time,
                value: clampDb((key.value ?? 0) + d.deltaDb),
                easing: key.easing,
              }));
        void run("history.volume", list);
        break;
      }
      default:
        break;
    }
  };

  const onDoubleClick = (e: MouseEvent<HTMLCanvasElement>) => {
    const { x, y } = point(e);
    const l = latest.current;
    const marker =
      y < RULER_HEIGHT ? markerAt(x) : laneMarkerAt(l.sequence, l.rows, l.view, x, trackY(y));
    if (marker) {
      setRenaming({
        id: marker.id,
        x: timeToX(flicksToSeconds(marker.time), latest.current.view),
        label: marker.label,
      });
      return;
    }
    // Dossier de groupe replié (0.6.1) : un double-clic sur sa ligne le déplie.
    const row = y >= RULER_HEIGHT ? rowAt(l.rows, trackY(y)) : null;
    if (row?.folder === "closed") setFolderOpen(row.track.id, true);
  };

  const onContextMenu = (e: MouseEvent<HTMLCanvasElement>) => {
    const { x, y } = point(e);
    const l = latest.current;
    const picked = pickTimeline(
      {
        sequence: l.sequence,
        rows: l.rows,
        view: l.view,
        width: l.size.width,
        height: l.size.height,
      },
      x,
      y,
    );
    setContextRef(picked?.ref ?? null);
    setMenuTarget(null);
    setSplitAt(null);
    if (y < RULER_HEIGHT) return;
    // V4 : clic droit sur une poignée de fondu (formes) ou sur une transition.
    const fadeHit = hitFadeHandle(l.rows, l.view, x, trackY(y));
    if (fadeHit) {
      setMenuTarget({
        type: "fade",
        clip: fadeHit.clip.id,
        edge: fadeHit.edge,
        kind: fadeHit.row.track.kind,
      });
    } else {
      const transitionHit = hitTransition(l.rows, l.view, x, trackY(y));
      if (transitionHit) {
        selectTransition(transitionHit.id);
        setMenuTarget({ type: "transition", id: transitionHit.id });
        return;
      }
    }
    const hit = hitClip(latest.current.rows, latest.current.view, x, trackY(y));
    // Clic droit dans le vide : la sélection précédente (peut-être hors champ) n'est plus visée.
    if (!hit) selectClips([]);
    else if (!selectionStore.get().clips.includes(hit.clip.id)) selectClips(groupOf(hit.clip.id));
    // « Scinder ici » : au point cliqué, si le clip peut l'être à cet endroit.
    const at = hit ? bladeTime(x) : 0;
    setSplitAt(
      hit && !hit.row.track.locked && at > clipStart(hit.clip) && at < clipEnd(hit.clip)
        ? { clip: hit.clip.id, seconds: at }
        : null,
    );
  };

  return {
    point,
    trackY,
    snap,
    groupOf,
    findClip,
    ghost,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onDoubleClick,
    onContextMenu,
  };
}
