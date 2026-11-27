import { type MutableRefObject, type RefObject, useEffect } from "react";
import type { Clip, Command_Deserialize } from "../../bindings";
import { tk } from "../../i18n";
import { newId } from "../../lib/store";
import { run } from "../../project/dispatch";
import { applyTile, effectDragStore, videoClipsOf } from "../../project/effects";
import {
  mediaDuration,
  type PlacedItem,
  placeMediaBatch,
  placeMediaEdit,
} from "../../project/placement";
import { addTransition, transitionHoverStore } from "../../project/retouch";
import { projectStore } from "../../project/useProject";
import { pref } from "../../settings/prefs";
import { graphicDragStore } from "../../state/graphicDrag";
import { mediaDragStore } from "../../state/mediaDrag";
import { osDragStore } from "../../state/osDrop";
import { selectionStore } from "../../state/selection";
import { transitionDragStore } from "../../state/transitionDrag";
import { flicksToSeconds, formatTimecode, secondsToFlicks, snapToFrame } from "../../time";
import { placeGraphic } from "../text/textActions";
import { EMPTY_OVERLAY, type Ghost, type Overlay } from "./draw";
import { cutNear, hitClip, type Row, rowAt, xToTime } from "./geometry";
import { markLanded } from "./landed";
import { type Drag, dropClip } from "./timelineModel";
import type { TimelineLatest } from "./useTimelineGestures";

/** Touches tenues pendant un glisser depuis le panneau Médias. */
let dropKeys = { alt: false, mod: false };

/**
 * Ce que fait un dépôt sur une place prise (P1-1) : Alt remplace ; Ctrl/Cmd fait l'inverse du
 * réglage (nouvelle piste ↔ insertion). Pur, testé.
 */
export function dropMode(
  keys: { alt: boolean; mod: boolean },
  setting: string,
): "newTrack" | "insert" | "overwrite" {
  if (keys.alt) return "overwrite";
  const insert = setting === "insert";
  return insert !== keys.mod ? "insert" : "newTrack";
}

/** Ce que les dépôts partagent avec le panneau et ses gestes. */
export type DropContext = {
  latest: MutableRefObject<TimelineLatest>;
  drag: MutableRefObject<Drag | null>;
  overlay: MutableRefObject<Overlay>;
  canvasRef: RefObject<HTMLCanvasElement | null>;
  requestDraw: () => void;
  point: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  trackY: (y: number) => number;
  snap: (
    times: number[],
    exclude: ReadonlySet<string>,
  ) => { offset: number; target: number } | null;
  ghost: (clip: Clip, row: Row, start: number, end: number, sourceIn: number) => Ghost;
};

/**
 * Dépôts sur la timeline : médias du panneau Médias, fichiers de l'OS, effets (0.5) et
 * transitions (V4). Chaque source a son store ; on s'abonne une fois, l'état courant est lu
 * par `latest`.
 */
export function useTimelineDrops(ctx: DropContext): void {
  const { latest, drag, overlay, canvasRef, requestDraw, point, trackY, snap, ghost } = ctx;

  // Dépôt d'un média glissé depuis le panneau Médias.
  // biome-ignore lint/correctness/useExhaustiveDependencies: les fonctions utilisées lisent l'état courant via `latest` ; un seul abonnement suffit
  useEffect(() => {
    // Modificateurs pendant le glisser (le panneau Médias ne les transmet pas) : Ctrl/Cmd =
    // insérer, Alt = remplacer. Les changer sans bouger la souris met l'aperçu à jour.
    const onKey = (e: KeyboardEvent) => {
      const next = { alt: e.altKey, mod: e.ctrlKey || e.metaKey };
      if (next.alt === dropKeys.alt && next.mod === dropKeys.mod) return;
      dropKeys = next;
      if (mediaDragStore.get()) update();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", onKey, true);
    const update = () => {
      const dragState = mediaDragStore.get();
      const canvas = canvasRef.current;
      const l = latest.current;
      const projectNow = projectStore.get().project;
      if (!canvas || !projectNow || !l.sequence) return;
      const rect = canvas.getBoundingClientRect();
      const inside =
        dragState &&
        dragState.x >= rect.left &&
        dragState.x <= rect.right &&
        dragState.y >= rect.top &&
        dragState.y <= rect.bottom;
      if (!dragState || !inside) {
        if (overlay.current.ghosts.length > 0 && !drag.current) {
          overlay.current = EMPTY_OVERLAY;
          requestDraw();
        }
        return;
      }
      const ids = dragState.media.filter((id) =>
        projectNow.media.some((m) => m.id === id && m.info),
      );
      if (ids.length === 0) return;
      const { x, y } = point({ clientX: dragState.x, clientY: dragState.y });
      const hovered = rowAt(l.rows, trackY(y));
      const total = flicksToSeconds(
        ids.reduce(
          (sum, id) =>
            sum +
            mediaDuration(
              projectNow,
              projectNow.media.find((m) => m.id === id),
            ),
          0,
        ),
      );
      let at = Math.max(0, xToTime(x, l.view));
      const s = snap([at, at + total], new Set());
      if (s) at = Math.max(0, at + s.offset);
      at = snapToFrame(at, l.sequence.fps);
      const fps = l.sequence.fps;
      const where = formatTimecode(at, fps);
      const rowOf = (kind: string, trackId: string | null) =>
        l.rows.find((r) => r.track.id === trackId) ??
        (hovered?.track.kind === kind ? hovered : null) ??
        l.rows.find((r) => r.track.kind === kind);
      const ghostsOf = (items: PlacedItem[], trackId: string | null) =>
        items.flatMap((item) => {
          const row = rowOf(item.kind, item.kind === "video" ? trackId : null);
          if (!row) return [];
          const start = flicksToSeconds(item.start);
          const end = start + flicksToSeconds(item.duration);
          return [ghost(dropClip(item.media, item.start, item.duration), row, start, end, 0)];
        });
      const land = (label: string, commands: Command_Deserialize[]) => {
        overlay.current = EMPTY_OVERLAY;
        requestDraw();
        const added = commands.flatMap((c) => (c.type === "AddClip" ? [c.id] : []));
        void run(label, commands).then((ok) => {
          if (ok) markLanded(added);
        });
      };

      // Place prise sur la piste survolée : insérer ou remplacer selon les touches (P1-1).
      const batch = placeMediaBatch(projectNow, ids, secondsToFlicks(at), newId, hovered?.track.id);
      const mode = dropMode(dropKeys, pref<string>("editing.dropMode"));
      const editable = hovered && !hovered.track.locked;
      if (batch.newTrack && editable && mode !== "newTrack") {
        const edit = placeMediaEdit(
          projectNow,
          ids,
          secondsToFlicks(at),
          mode,
          newId,
          hovered.track.id,
        );
        if (dragState.dropped) {
          land(mode === "insert" ? "history.insert" : "history.overwrite", edit.commands);
          return;
        }
        // Insertion : la suite de la piste recule, montrée en fantômes décalés.
        const shifted =
          mode === "insert"
            ? hovered.track.clips
                .filter((c) => flicksToSeconds(c.timeline_start) >= at - 1e-6)
                .map((c) =>
                  ghost(
                    c,
                    hovered,
                    flicksToSeconds(c.timeline_start) + total,
                    flicksToSeconds(c.timeline_start + c.duration) + total,
                    flicksToSeconds(c.source_in),
                  ),
                )
            : [];
        overlay.current = {
          ...EMPTY_OVERLAY,
          ghosts: [...ghostsOf(edit.items, hovered.track.id), ...shifted],
          dimmed: new Set(shifted.map((g) => g.clip.id)),
          insertAt: mode === "insert" ? { row: hovered, at } : null,
          snapAt: s?.target ?? null,
          label: `${where} · ${tk(mode === "insert" ? "timeline.dropInsert" : "timeline.dropOverwrite")}`,
          hint: tk(mode === "insert" ? "timeline.dropInsertHint" : "timeline.dropOverwriteHint"),
        };
        requestDraw();
        return;
      }

      // Par défaut, jamais destructif : place prise = nouvelle piste pour le lot (rien ne recule).
      if (dragState.dropped) {
        land(batch.newTrack ? "history.placeNewTrack" : "history.place", batch.commands);
        return;
      }
      const createdVideo = batch.commands.some(
        (c) => c.type === "AddTrack" && c.id === batch.videoTrack,
      );
      overlay.current = {
        ...EMPTY_OVERLAY,
        ghosts: ghostsOf(batch.items, createdVideo ? null : batch.videoTrack),
        snapAt: s?.target ?? null,
        // Où le premier clip va tomber, et ce qui va se passer si la place est prise.
        label: batch.newTrack ? `${where} · ${tk("timeline.dropNewTrack")}` : where,
        hint: batch.newTrack && editable ? tk("timeline.dropNewTrackHint") : null,
        // La piste qui sera créée, en rangée fantôme (vidéo : au-dessus, son : dessous).
        newTrack: batch.newTrack
          ? { kind: createdVideo ? "video" : "audio", above: createdVideo }
          : null,
      };
      requestDraw();
    };
    const off = mediaDragStore.subscribe(update);
    return () => {
      off();
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", onKey, true);
    };
  }, [requestDraw]);

  // Fichiers glissés depuis le Finder ou l'explorateur : avant l'import, on ne connaît pas
  // leur durée. On montre donc l'instant où ils tomberont, la piste visée et une étiquette.
  // biome-ignore lint/correctness/useExhaustiveDependencies: les fonctions utilisées lisent l'état courant via `latest` ; un seul abonnement suffit
  useEffect(() => {
    let shown = false;
    return osDragStore.subscribe(() => {
      const hover = osDragStore.get();
      const canvas = canvasRef.current;
      const l = latest.current;
      const rect = canvas?.getBoundingClientRect();
      const inside =
        hover &&
        rect &&
        hover.x >= rect.left &&
        hover.x <= rect.right &&
        hover.y >= rect.top &&
        hover.y <= rect.bottom;
      if (!inside || !l.sequence) {
        if (shown && !drag.current) {
          shown = false;
          overlay.current = EMPTY_OVERLAY;
          requestDraw();
        }
        return;
      }
      const { x, y } = point({ clientX: hover.x, clientY: hover.y });
      const at = snapToFrame(Math.max(0, xToTime(x, l.view)), l.sequence.fps);
      shown = true;
      overlay.current = {
        ...EMPTY_OVERLAY,
        snapAt: at,
        tip: { x, y, text: `${formatTimecode(at, l.sequence.fps)} · ${tk("timeline.dropFiles")}` },
      };
      requestDraw();
    });
  }, [requestDraw]);

  // Texte, forme ou sticker glissé depuis le panneau Texte : l'instant visé (trait) et son
  // temps s'affichent, la piste visée est prise si elle est libre.
  // biome-ignore lint/correctness/useExhaustiveDependencies: les fonctions utilisées lisent l'état courant via `latest` ; un seul abonnement suffit
  useEffect(() => {
    let shown = false;
    return graphicDragStore.subscribe(() => {
      const dragState = graphicDragStore.get();
      const canvas = canvasRef.current;
      const l = latest.current;
      if (!canvas || !l.sequence) return;
      const rect = canvas.getBoundingClientRect();
      const inside =
        dragState &&
        dragState.x >= rect.left &&
        dragState.x <= rect.right &&
        dragState.y >= rect.top &&
        dragState.y <= rect.bottom;
      if (!dragState || !inside) {
        if (shown && !drag.current) {
          shown = false;
          overlay.current = EMPTY_OVERLAY;
          requestDraw();
        }
        return;
      }
      const { x, y } = point({ clientX: dragState.x, clientY: dragState.y });
      const at = snapToFrame(Math.max(0, xToTime(x, l.view)), l.sequence.fps);
      const s = snap([at], new Set());
      const placedAt = s ? snapToFrame(Math.max(0, at + s.offset), l.sequence.fps) : at;
      const hovered = rowAt(l.rows, trackY(y));
      if (dragState.dropped) {
        shown = false;
        overlay.current = EMPTY_OVERLAY;
        requestDraw();
        placeGraphic(dragState.item, {
          seconds: placedAt,
          ...(hovered?.track.kind === "video" ? { track: hovered.track.id } : {}),
        });
        return;
      }
      shown = true;
      overlay.current = {
        ...EMPTY_OVERLAY,
        snapAt: s?.target ?? placedAt,
        tip: { x, y, text: `${formatTimecode(placedAt, l.sequence.fps)} · ${tk("text.dropHere")}` },
      };
      requestDraw();
    });
  }, [requestDraw]);

  // Effet glissé depuis le panneau Effets (0.5) : le clip vidéo sous le pointeur s'entoure, l'effet
  // est posé au relâchement (sur toute la sélection si ce clip en fait partie, comme ailleurs).
  // Le zoom d'impact part de l'instant visé.
  // biome-ignore lint/correctness/useExhaustiveDependencies: les fonctions utilisées lisent l'état courant via `latest` ; un seul abonnement suffit
  useEffect(() => {
    return effectDragStore.subscribe(() => {
      const dragState = effectDragStore.get();
      const canvas = canvasRef.current;
      const l = latest.current;
      if (!canvas || !l.sequence) return;
      const rect = canvas.getBoundingClientRect();
      const inside =
        dragState &&
        dragState.x >= rect.left &&
        dragState.x <= rect.right &&
        dragState.y >= rect.top &&
        dragState.y <= rect.bottom;
      const { x, y } = dragState
        ? point({ clientX: dragState.x, clientY: dragState.y })
        : { x: 0, y: 0 };
      const hit = inside ? hitClip(l.rows, l.view, x, trackY(y)) : null;
      const target = hit?.row.track.kind === "video" ? hit.clip : null;
      if (dragState?.dropped) {
        overlay.current = EMPTY_OVERLAY;
        requestDraw();
        if (!target) return;
        const selected = selectionStore.get().clips;
        const clips = selected.includes(target.id) ? videoClipsOf(l.sequence, selected) : [target];
        void applyTile(dragState.tile, clips, l.sequence, xToTime(x, l.view)).then((ok) => {
          if (ok) markLanded(clips.map((c) => c.id));
        });
        return;
      }
      overlay.current = target ? { ...EMPTY_OVERLAY, effectTarget: target.id } : EMPTY_OVERLAY;
      requestDraw();
    });
  }, [requestDraw]);

  // Survol d'une vignette du panneau Transitions : la coupe qu'un clic viserait s'allume (P1-2).
  // biome-ignore lint/correctness/useExhaustiveDependencies: un seul abonnement, l'état courant est lu à chaque fois
  useEffect(() => {
    return transitionHoverStore.subscribe(() => {
      if (drag.current || transitionDragStore.get()) return;
      const hover = transitionHoverStore.get();
      overlay.current = hover ? { ...EMPTY_OVERLAY, transitionTarget: hover } : EMPTY_OVERLAY;
      requestDraw();
    });
  }, [requestDraw]);

  // Transition glissée depuis le panneau Transitions (V4) : la coupe visée s'allume, la
  // transition est posée au relâchement.
  // biome-ignore lint/correctness/useExhaustiveDependencies: les fonctions utilisées lisent l'état courant via `latest` ; un seul abonnement suffit
  useEffect(() => {
    return transitionDragStore.subscribe(() => {
      const dragState = transitionDragStore.get();
      const canvas = canvasRef.current;
      const l = latest.current;
      if (!canvas || !l.sequence) return;
      const rect = canvas.getBoundingClientRect();
      const inside =
        dragState &&
        dragState.x >= rect.left &&
        dragState.x <= rect.right &&
        dragState.y >= rect.top &&
        dragState.y <= rect.bottom;
      const { x, y } = dragState
        ? point({ clientX: dragState.x, clientY: dragState.y })
        : { x: 0, y: 0 };
      const cut = inside ? cutNear(l.rows, l.view, x, trackY(y)) : null;
      if (dragState?.dropped) {
        overlay.current = EMPTY_OVERLAY;
        requestDraw();
        if (cut) {
          // Sur une piste audio, seul le fondu enchaîné a un sens.
          const kind = cut.row.track.kind === "audio" ? "crossfade" : dragState.kind;
          void addTransition(cut.left.id, kind);
        }
        return;
      }
      overlay.current = cut
        ? { ...EMPTY_OVERLAY, transitionTarget: { trackId: cut.row.track.id, at: cut.at } }
        : EMPTY_OVERLAY;
      requestDraw();
    });
  }, [requestDraw]);
}
