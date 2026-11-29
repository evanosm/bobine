import type { MutableRefObject, PointerEvent } from "react";
import { IS_MAC } from "../../actions/shortcuts";
import type { Clip, KeyframeRef, Rational } from "../../bindings";
import i18n from "../../i18n";
import { isGraphic, mediaOf } from "../../project/clipSource";
import { fadeSeconds, material, meanRate, stretchBounds } from "../../project/clipTiming";
import { refKey, selectKeyframes } from "../../project/keyframes";
import { seekTo } from "../../project/playhead";
import { projectStore } from "../../project/useProject";
import { selectClips } from "../../state/selection";
import {
  flicksToSeconds,
  formatTimecode,
  frameSeconds,
  secondsToFlicks,
  snapToFrame,
} from "../../time";
import { EMPTY_OVERLAY, type Ghost, type Overlay } from "./draw";
import {
  clipEnd,
  clipMarkerTimes,
  clipStart,
  dbPerPixel,
  keysInRect,
  type Row,
  rowAt,
  xToTime,
} from "./geometry";
import {
  clampMove,
  clampRoll,
  clampSlide,
  clampSlip,
  clampTrimToNeighbors,
  type MediaSeconds,
} from "./gestureBounds";
import { scaleBounds } from "./keyScale";
import { type Drag, signedTimecode, volumeAt } from "./timelineModel";
import { trackShift } from "./trackShift";
import { moveTransitionEdge, transitionTip } from "./transitionEdge";
import type { TimelineLatest } from "./useTimelineGestures";

/** Outils des gestes dont l'aperçu a besoin (fournis par `useTimelineGestures`). */
export type PreviewKit = {
  latest: MutableRefObject<TimelineLatest>;
  overlay: MutableRefObject<Overlay>;
  fps: Rational;
  trackY: (y: number) => number;
  snap: (
    times: number[],
    exclude: ReadonlySet<string>,
  ) => { offset: number; target: number } | null;
  ghost: (clip: Clip, row: Row, start: number, end: number, sourceIn: number) => Ghost;
  findClip: (id: string) => [Clip, Row] | null;
  groupOf: (clipId: string) => string[];
  keysDelta: (
    refs: KeyframeRef[],
    wanted: number,
    noSnap: boolean,
  ) => { delta: number; snapAt: number | null };
  mediaSeconds: MediaSeconds;
};

/**
 * Aperçu d'un glissement en cours (knowledge/04) : rien n'est envoyé, `overlay` montre le
 * résultat (fantômes, étiquettes, repères) et `d` garde le décalage prévu pour le relâchement.
 * Renvoie `false` quand il n'y a rien à redessiner.
 */
export function previewDrag(
  d: Drag,
  x: number,
  y: number,
  e: PointerEvent<HTMLCanvasElement>,
  kit: PreviewKit,
): boolean {
  const { latest, overlay, fps, trackY, ghost, findClip, groupOf, keysDelta, mediaSeconds } = kit;
  // Maj maintenue = sans aimantation, pour tous les glisser (comme les keyframes, V5).
  const snap: PreviewKit["snap"] = (times, exclude) =>
    e.shiftKey ? null : kit.snap(times, exclude);
  const l = latest.current;
  const mod = IS_MAC ? "⌘" : "Ctrl";
  const dt = (x - ("startX" in d ? d.startX : 0)) / l.view.pxPerSecond;
  const seq = l.sequence;
  switch (d.kind) {
    case "scrub":
      seekTo(Math.max(0, xToTime(x, l.view)));
      return false;
    case "marker": {
      d.moved = d.moved || Math.abs(x - d.startX) > 2;
      let time = Math.max(0, d.origin + dt);
      const s = snap([time], new Set([d.id]));
      if (s) time += s.offset;
      d.time = time;
      overlay.current = {
        ...EMPTY_OVERLAY,
        markerDrag: { id: d.id, time },
        snapAt: s?.target ?? null,
      };
      break;
    }
    case "move": {
      if (!seq) return false;
      d.moved = d.moved || Math.abs(x - d.startX) > 3;
      if (!d.moved) return false;
      const clips = seq.tracks.flatMap((tr) => tr.clips).filter((c) => d.ids.includes(c.id));
      const earliest = Math.min(...clips.map(clipStart));
      let delta = Math.max(dt, -earliest);
      // Les bords ET les marqueurs des clips glissés s'aimantent aux autres repères.
      const dragged = new Set(d.ids);
      const s = snap(
        [...clips.flatMap((c) => [clipStart(c), clipEnd(c)]), ...clipMarkerTimes(seq, dragged)].map(
          (t) => t + delta,
        ),
        dragged,
      );
      if (s) delta = Math.max(delta + s.offset, -earliest);
      // Changement de piste (0.6.3) : le décalage de l'ancre s'applique à toute la sélection,
      // chaque clip sur les pistes de son type ; le son lié suit sa vidéo.
      const row = rowAt(l.rows, trackY(y));
      const trackMove =
        row && row.track.kind === d.anchorRow.track.kind
          ? trackShift(seq, l.rows, d.ids, d.anchorRow.track.id, row.track.id)
          : null;
      d.targets = trackMove?.targets ?? new Map();
      const anchorTarget = d.targets.get(d.anchor.id);
      d.targetRow = anchorTarget ? (l.rows.find((r) => r.track.id === anchorTarget) ?? null) : null;
      // Place prise : le clip se colle au voisin ; sans place du tout, il ne bouge pas et le
      // fantôme le dit (audit timeline-1), au lieu d'un refus au relâchement.
      const moving = new Map(
        [...d.ids, ...d.targets.keys()].flatMap((id) => {
          const found = findClip(id);
          return found ? [[id, found] as const] : [];
        }),
      );
      const moves = [...moving.values()].map(([c, r]) => ({
        clip: c,
        track: d.targets.get(c.id) ?? r.track.id,
      }));
      const free = clampMove(seq, moves, delta);
      const wasBlocked = d.blocked === true;
      d.blocked = free === null;
      delta = free ?? 0;
      // Refus : un petit « non » à l'instant où la place manque, gardé tant qu'elle manque.
      const refusedAt = d.blocked
        ? wasBlocked
          ? (overlay.current.refusedAt ?? performance.now())
          : performance.now()
        : null;
      // Un groupe lié bouge en entier : Alt au clic l'aurait séparé.
      const linked = clips.some((c) => {
        const group = groupOf(c.id);
        return group.length > 1 && group.every((id) => d.ids.includes(id));
      });
      d.delta = delta;
      const ghosts: Ghost[] = [];
      for (const row of l.rows) {
        for (const clip of row.track.clips) {
          if (!d.ids.includes(clip.id) && !d.targets.has(clip.id)) continue;
          const to = d.targets.get(clip.id);
          const targetRow = (to && l.rows.find((r) => r.track.id === to)) || row;
          ghosts.push(
            ghost(
              clip,
              targetRow,
              clipStart(clip) + delta,
              clipEnd(clip) + delta,
              flicksToSeconds(clip.source_in),
            ),
          );
        }
      }
      // Où le clip va tomber, et de combien il bouge (« 00:00:04:12 · +00:00:01:03 »).
      const shift = formatTimecode(Math.abs(delta), seq.fps);
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts,
        dimmed: new Set(d.ids),
        snapAt: s?.target ?? null,
        label: d.blocked
          ? i18n.t("timeline.noRoom")
          : `${formatTimecode(clipStart(d.anchor) + delta, seq.fps)} · ${delta < 0 ? "−" : "+"}${shift}`,
        refusedAt,
        // Ce que les touches changent, sans aller le chercher dans l'aide (audit P1-4).
        hint: linked ? i18n.t("timeline.hintMoveLinked") : i18n.t("timeline.hintNoSnap"),
      };
      break;
    }
    case "trim": {
      d.moved = d.moved || Math.abs(x - d.startX) > 2;
      // Ctrl/Cmd peut se prendre ou se lâcher pendant le geste : l'aperçu suit (audit P1-4).
      d.ripple = e.ctrlKey || e.metaKey;
      const { clip, edge } = d;
      const start = clipStart(clip);
      const end = clipEnd(clip);
      const oneFrame = frameSeconds(seq?.fps ?? fps);
      const asset = projectStore.get().project?.media.find((m) => m.id === mediaOf(clip));
      // Image fixe, texte ou forme (V3) : s'étire à volonté.
      const still = asset?.info?.kind === "image" || isGraphic(clip);
      // Alt sur le bord droit d'une vidéo ou d'un son (0.6.5) : étirer, la vitesse suit.
      d.stretch = e.altKey && edge === "end" && !still && asset !== undefined;
      if (d.stretch) {
        const [shortest, longest] = stretchBounds(clip);
        let delta = dt;
        const s = snap([end + delta], new Set(groupOf(clip.id)));
        if (s) delta += s.offset;
        delta = Math.min(Math.max(delta, shortest - (end - start)), longest - (end - start));
        delta = Math.max(delta, -(end - start - oneFrame));
        if (!d.ripple && seq) delta = clampTrimToNeighbors(seq, groupOf(clip.id), edge, delta);
        d.delta = delta;
        const length = end - start + delta;
        overlay.current = {
          ...EMPTY_OVERLAY,
          ghosts: groupOf(clip.id).flatMap((id) => {
            const found = findClip(id);
            if (!found) return [];
            const [c, row] = found;
            return [ghost(c, row, clipStart(c), clipEnd(c) + delta, flicksToSeconds(c.source_in))];
          }),
          dimmed: new Set(groupOf(clip.id)),
          snapAt: s?.target ?? null,
          label: i18n.t("timeline.stretchTip", {
            duration: formatTimecode(length, seq?.fps ?? fps),
            percent: Math.round((meanRate(clip) * (end - start) * 100) / length),
          }),
          hint: i18n.t("timeline.hintStretch"),
        };
        break;
      }
      const mediaEnd = asset?.info
        ? flicksToSeconds(asset.info.duration)
        : Number.POSITIVE_INFINITY;
      let delta = dt;
      const moving = edge === "start" ? start : end;
      const s = snap([moving + delta], new Set(groupOf(clip.id)));
      if (s) delta += s.offset;
      // Bornes : au moins une frame, et pas au-delà du média (sauf image fixe), selon la
      // vitesse et le sens du clip (V4).
      const room = material(clip, still || !Number.isFinite(mediaEnd) ? null : mediaEnd);
      if (edge === "start") {
        delta = Math.min(delta, end - start - oneFrame);
        delta = Math.max(delta, -room.before);
        delta = Math.max(delta, -start);
      } else {
        delta = Math.max(delta, -(end - start - oneFrame));
        delta = Math.min(delta, room.after);
      }
      // Sans ripple, le bord s'arrête contre le voisin (audit timeline-2).
      if (!d.ripple && seq) delta = clampTrimToNeighbors(seq, groupOf(clip.id), edge, delta);
      d.delta = delta;
      const ghosts = groupOf(clip.id).flatMap((id) => {
        const found = findClip(id);
        if (!found) return [];
        const [c, row] = found;
        const cs = clipStart(c);
        const ce = clipEnd(c);
        const si = flicksToSeconds(c.source_in);
        return edge === "start"
          ? [ghost(c, row, d.ripple ? cs : cs + delta, ce, si + delta)]
          : [ghost(c, row, cs, ce + delta, si)];
      });
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts,
        dimmed: new Set(groupOf(clip.id)),
        snapAt: s?.target ?? null,
        // Nouvelle durée et décalage du bord (« Durée 00:00:03:10 · −00:00:00:05 »).
        label: i18n.t("timeline.trimTip", {
          duration: formatTimecode(
            end - start + (edge === "start" ? -delta : delta),
            seq?.fps ?? fps,
          ),
          delta: signedTimecode(delta, seq?.fps ?? fps),
        }),
        hint: d.ripple
          ? i18n.t("timeline.hintRippleOn")
          : i18n.t("timeline.hintRipple", { key: mod }),
      };
      break;
    }
    case "roll": {
      let delta = dt;
      const s = snap([clipEnd(d.left) + delta], new Set([d.left.id, d.right.id]));
      if (s) delta += s.offset;
      // Bornes du moteur (audit timeline-3) ; un tremblement de 2 px ne fait rien.
      delta =
        Math.abs(x - d.startX) <= 2
          ? 0
          : clampRoll(d.left, d.right, delta, frameSeconds(seq?.fps ?? fps), mediaSeconds);
      d.delta = delta;
      const leftRow = findClip(d.left.id)?.[1];
      const rightRow = findClip(d.right.id)?.[1];
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts: [
          ...(leftRow
            ? [
                ghost(
                  d.left,
                  leftRow,
                  clipStart(d.left),
                  clipEnd(d.left) + delta,
                  flicksToSeconds(d.left.source_in),
                ),
              ]
            : []),
          ...(rightRow
            ? [
                ghost(
                  d.right,
                  rightRow,
                  clipStart(d.right) + delta,
                  clipEnd(d.right),
                  flicksToSeconds(d.right.source_in) + delta,
                ),
              ]
            : []),
        ],
        dimmed: new Set([d.left.id, d.right.id]),
        hint: i18n.t("timeline.hintRoll"),
        snapAt: s?.target ?? null,
        label: i18n.t("timeline.trimTip", {
          duration: formatTimecode(clipEnd(d.left) - clipStart(d.left) + delta, seq?.fps ?? fps),
          delta: signedTimecode(delta, seq?.fps ?? fps),
        }),
      };
      break;
    }
    case "slip": {
      // Glisser vers la droite montre un passage plus tôt du média (comme Premiere).
      d.delta = Math.abs(x - d.startX) <= 2 ? 0 : clampSlip(d.clip, -dt, mediaSeconds);
      const row = findClip(d.clip.id)?.[1];
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts: row
          ? [
              ghost(
                d.clip,
                row,
                clipStart(d.clip),
                clipEnd(d.clip),
                flicksToSeconds(d.clip.source_in) + d.delta,
              ),
            ]
          : [],
        label: i18n.t("timeline.slipTip", { delta: signedTimecode(d.delta, seq?.fps ?? fps) }),
      };
      break;
    }
    case "slide": {
      d.delta =
        Math.abs(x - d.startX) <= 2 || !seq
          ? 0
          : clampSlide(seq, d.clip, dt, frameSeconds(seq.fps), mediaSeconds);
      const row = findClip(d.clip.id)?.[1];
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts: row
          ? [
              ghost(
                d.clip,
                row,
                clipStart(d.clip) + d.delta,
                clipEnd(d.clip) + d.delta,
                flicksToSeconds(d.clip.source_in),
              ),
            ]
          : [],
        dimmed: new Set([d.clip.id]),
        label: signedTimecode(d.delta, seq?.fps ?? fps),
      };
      break;
    }
    case "fade": {
      d.moved = d.moved || Math.abs(x - d.startX) > 1;
      const rate = l.sequence?.fps ?? fps;
      const start = clipStart(d.clip);
      const end = clipEnd(d.clip);
      const at = xToTime(x, l.view);
      const { fadeIn, fadeOut } = fadeSeconds(d.clip);
      const room = Math.max(0, end - start - (d.edge === "in" ? fadeOut : fadeIn));
      const wanted = d.edge === "in" ? at - start : end - at;
      // Magnétisme sur les images (knowledge/12) : la durée est un nombre entier d'images.
      const seconds = snapToFrame(Math.min(room, Math.max(0, wanted)), rate);
      d.seconds = seconds;
      const frames = Math.round((seconds * rate.num) / rate.den);
      overlay.current = {
        ...EMPTY_OVERLAY,
        fade: {
          clipId: d.clip.id,
          edge: d.edge,
          seconds,
          label: i18n.t("timeline.fadeTip", { seconds: seconds.toFixed(2), frames }),
        },
      };
      break;
    }
    case "transitionEdge": {
      const rate = l.sequence?.fps ?? fps;
      const seconds = moveTransitionEdge(d, x, xToTime(x, l.view), rate);
      if (!d.moved) return false;
      overlay.current = {
        ...EMPTY_OVERLAY,
        transitionDrag: { id: d.id, seconds, label: transitionTip(seconds, rate) },
      };
      break;
    }
    case "volume": {
      d.moved = d.moved || Math.abs(y - d.startY) > 1;
      const row = findClip(d.clip.id)?.[1];
      const h = row ? row.height - 5 : 40;
      d.deltaDb = Math.round(-(y - d.startY) * dbPerPixel(h) * 10) / 10;
      const keyed = d.clip.props.volume_db.type === "keyframed";
      const base = keyed ? 0 : volumeAt(d.clip, 0);
      const shown = Math.round((base + d.deltaDb) * 10) / 10;
      overlay.current = {
        ...EMPTY_OVERLAY,
        volume: {
          clipId: d.clip.id,
          deltaDb: d.deltaDb,
          label: keyed
            ? i18n.t("timeline.volumeShift", { db: d.deltaDb > 0 ? `+${d.deltaDb}` : d.deltaDb })
            : i18n.t("timeline.volumeTip", { db: shown }),
        },
      };
      break;
    }
    case "keys": {
      d.moved = d.moved || Math.abs(x - d.startX) > 3;
      if (!d.moved) return false;
      // Maj désactive le magnétisme pendant le glissement (knowledge/12, V5).
      const { delta, snapAt } = keysDelta(d.refs, dt, e.shiftKey);
      d.delta = delta;
      const rate = l.sequence?.fps ?? fps;
      const frames = Math.round((delta * rate.num) / rate.den);
      const sign = delta > 0 ? "+" : delta < 0 ? "−" : "";
      overlay.current = {
        ...EMPTY_OVERLAY,
        keys: { moved: new Set(d.refs.map(refKey)), to: (_clip, local) => local + delta },
        snapAt,
        tip: {
          x,
          y,
          text: i18n.t("keyframes.shiftTip", {
            seconds: `${sign}${Math.abs(delta).toFixed(2)}`,
            frames: `${sign}${Math.abs(frames)}`,
          }),
        },
      };
      break;
    }
    case "keyScale": {
      d.moved = d.moved || Math.abs(x - d.startX) > 3;
      if (!d.moved || !seq) return false;
      // Bornes du facteur : chaque keyframe reste dans son clip, à une image de ses voisines.
      const frame = secondsToFlicks(frameSeconds(seq.fps));
      const [low, high] = scaleBounds(seq, d.refs, d.pivotFlicks, frame);
      let edge = d.edge + dt;
      const s = e.shiftKey ? null : snap([edge], new Set());
      if (s) edge += s.offset;
      // Le bord tombe sur une image : l'aperçu montre ce que la commande fera.
      edge = snapToFrame(edge, seq.fps);
      const wanted = (edge - d.pivot) / (d.edge - d.pivot);
      d.bounds = [low, high];
      d.factor = Math.min(high, Math.max(low, wanted));
      const factor = d.factor;
      const pivot = d.pivot;
      overlay.current = {
        ...EMPTY_OVERLAY,
        keys: {
          moved: new Set(d.refs.map(refKey)),
          to: (clip, local) => pivot + (clipStart(clip) + local - pivot) * factor - clipStart(clip),
        },
        snapAt: s?.target ?? null,
        tip: { x, y, text: i18n.t("keyframes.scaleTip", { percent: Math.round(factor * 100) }) },
      };
      break;
    }
    case "keyMarquee": {
      overlay.current = { ...EMPTY_OVERLAY, marquee: { x0: d.x0, y0: d.y0, x1: x, y1: y } };
      const rect = {
        x0: Math.min(d.x0, x),
        x1: Math.max(d.x0, x),
        y0: trackY(Math.min(d.y0, y)),
        y1: trackY(Math.max(d.y0, y)),
      };
      const found = keysInRect(l.rows, l.view, rect, l.expanded).map(
        (k): KeyframeRef => ({ clip: k.clip.id, prop: k.prop, time: k.time }),
      );
      const seen = new Set(d.base.map(refKey));
      selectKeyframes([...d.base, ...found.filter((r) => !seen.has(refKey(r)))]);
      break;
    }
    case "marquee": {
      // Un tremblement du clic ne doit pas effacer l'espace vide qu'il vient de sélectionner.
      if (Math.abs(x - d.x0) < 3 && Math.abs(y - d.y0) < 3) return false;
      overlay.current = { ...EMPTY_OVERLAY, marquee: { x0: d.x0, y0: d.y0, x1: x, y1: y } };
      const [t0, t1] = [xToTime(Math.min(d.x0, x), l.view), xToTime(Math.max(d.x0, x), l.view)];
      const [y0, y1] = [trackY(Math.min(d.y0, y)), trackY(Math.max(d.y0, y))];
      const inside = l.rows
        .filter((r) => r.top + r.height > y0 && r.top < y1 && !r.track.locked)
        .flatMap((r) => r.track.clips)
        .filter((c) => clipEnd(c) > t0 && clipStart(c) < t1)
        .map((c) => c.id);
      selectClips([...new Set([...d.base, ...inside])]);
      break;
    }
  }
  return true;
}
