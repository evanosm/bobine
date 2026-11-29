import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { pickAt } from "../components/ai/pick/picker";
import { viewerAt, viewerImageRect } from "../components/text/graphicDrag";
import i18n from "../i18n";
import { notify } from "../lib/notifications";
import { newId } from "../lib/store";
import { run } from "../project/dispatch";
import { applyTile, type EffectTile, effectDragStore, videoClipsOf } from "../project/effects";
import { thumbSource } from "../project/effectThumbs";
import { placeMediaBatch } from "../project/placement";
import { playheadStore } from "../project/playhead";
import { addTransition, targetCut } from "../project/retouch";
import { activeSequence, projectStore } from "../project/useProject";
import { graphicDragStore } from "../state/graphicDrag";
import { mediaDragStore } from "../state/mediaDrag";
import { selectionStore } from "../state/selection";
import { transitionDragStore } from "../state/transitionDrag";
import { secondsToFlicks } from "../time";

/**
 * Glisser depuis le tiroir d'ajout (Scène, 0.6.1). Les panneaux publient leur glisser dans leurs
 * stores (médias, textes, effets, transitions) et la timeline pose au relâchement, comme avant.
 * Ici : la vignette prise se SOULÈVE et suit le pointeur, la zone de dépôt s'affiche en tirets
 * accent sur l'image, les dépôts sur l'image que les panneaux ne font pas eux-mêmes (média,
 * effet, transition ; le texte se pose déjà où on le lâche), et le tiroir se referme dès le dépôt.
 */

/** Vignette sous le pointeur au moment où il s'est enfoncé dans le tiroir (`rememberTile`). */
let pending: { element: HTMLElement; dx: number; dy: number } | null = null;

/** Appelé par le tiroir à chaque pointeur enfoncé : la vignette qui partira si on glisse. */
export function rememberTile(target: EventTarget | null, x: number, y: number): void {
  const element =
    target instanceof Element ? target.closest<HTMLElement>("[data-drawer-tile]") : null;
  if (!element) {
    pending = null;
    return;
  }
  const rect = element.getBoundingClientRect();
  pending = { element, dx: x - rect.left, dy: y - rect.top };
}

type Carried =
  | { kind: "media"; media: string[] }
  | { kind: "effect"; tile: EffectTile }
  | { kind: "transition"; transition: Parameters<typeof addTransition>[1] }
  | { kind: "graphic" };

type Drag = { carried: Carried; x: number; y: number; dropped: boolean };

/** Le glisser en cours, quel que soit le panneau qui l'a lancé. */
function currentDrag(): Drag | null {
  const media = mediaDragStore.get();
  if (media) return { ...media, carried: { kind: "media", media: media.media } };
  const effect = effectDragStore.get();
  if (effect) return { ...effect, carried: { kind: "effect", tile: effect.tile } };
  const transition = transitionDragStore.get();
  if (transition)
    return { ...transition, carried: { kind: "transition", transition: transition.kind } };
  const graphic = graphicDragStore.get();
  if (graphic) return { ...graphic, carried: { kind: "graphic" } };
  return null;
}

/**
 * Dépôt sur l'image, avec les règles de dépôt existantes : un média à la tête de lecture (place
 * libre ou nouvelle piste, jamais destructif), un effet sur le plan montré (les clips de sa
 * vignette), une transition sur la coupe visée par un clic.
 */
function dropOnImage(carried: Carried, aim: Aim | null): void {
  const project = projectStore.get().project;
  const sequence = activeSequence(project);
  if (!project || !sequence) return;
  const seconds = playheadStore.get().seconds;
  if (carried.kind === "media") {
    const batch = placeMediaBatch(project, carried.media, secondsToFlicks(seconds), newId);
    if (batch.commands.length > 0)
      void run(batch.newTrack ? "history.placeNewTrack" : "history.place", batch.commands);
  } else if (carried.kind === "effect") {
    // Lâché sur un calque (0.6.5, comme After Effects) : c'est lui qui le reçoit.
    const aimed = aim ? videoClipsOf(sequence, [aim.clip]) : [];
    if (aimed.length > 0) {
      void applyTile(carried.tile, aimed, sequence, seconds);
      return;
    }
    const source = thumbSource(sequence, selectionStore.get().clips, seconds);
    if (source) void applyTile(carried.tile, source.clips, sequence, seconds);
    else notify("info", i18n.t("effects.noClip"));
  } else if (carried.kind === "transition") {
    const cut = targetCut(sequence, selectionStore.get().clips, seconds);
    if (cut)
      void addTransition(
        cut.left.id,
        cut.track.kind === "audio" ? "crossfade" : carried.transition,
      );
    else notify("info", i18n.t("transitions.noCut"));
  }
}

type Rect = { left: number; top: number; width: number; height: number };
/** Calque de l'image sous le pointeur (surfaces de pointage du viewer, `pickAt`). */
type Aim = { clip: string; rect: Rect };

function aimAt(x: number, y: number): Aim | null {
  const hit = pickAt(x, y);
  if (hit?.ref.kind !== "layer") return null;
  const { x: left, y: top, width, height } = hit.rect;
  return { clip: hit.ref.clip, rect: { left, top, width, height } };
}

export function DragLift({ onDropped }: { onDropped: () => void }) {
  const [drag, setDrag] = useState<{ x: number; y: number } | null>(null);
  const [zone, setZone] = useState<{ rect: Rect; over: boolean } | null>(null);
  /** Contour du calque qui recevra l'effet lâché ici. */
  const [aimed, setAimed] = useState<Rect | null>(null);
  const ghost = useRef<HTMLDivElement>(null);
  const lifted = useRef<{ element: HTMLElement; dx: number; dy: number } | null>(null);
  const dropped = useRef(onDropped);
  dropped.current = onDropped;

  useEffect(() => {
    const update = () => {
      const now = currentDrag();
      if (!now) {
        lifted.current?.element.removeAttribute("data-lifted");
        lifted.current = null;
        pending = null;
        setDrag(null);
        setZone(null);
        setAimed(null);
        return;
      }
      if (!lifted.current && pending?.element.isConnected) {
        lifted.current = pending;
        pending.element.setAttribute("data-lifted", "");
      }
      const viewer = document.querySelector<HTMLElement>("[data-viewer-drop]");
      const image = viewer && viewerImageRect(viewer);
      const over = viewerAt(now.x, now.y) !== null;
      const aim = over && now.carried.kind === "effect" ? aimAt(now.x, now.y) : null;
      if (now.dropped) {
        setAimed(null);
        // Le texte se pose déjà là où on le lâche (`useGraphicDrag`).
        if (over && now.carried.kind !== "graphic") dropOnImage(now.carried, aim);
        // Relâché ailleurs que dans le tiroir (image, timeline…) : il a servi, il se replie.
        const target = document.elementFromPoint(now.x, now.y);
        if (!target?.closest("[data-library], [data-library-rail]")) dropped.current();
        return;
      }
      setDrag({ x: now.x, y: now.y });
      setAimed(aim?.rect ?? null);
      // La zone visible de l'image : ce que le tiroir ne recouvre pas.
      const drawer = document.querySelector("[data-library]")?.getBoundingClientRect();
      if (image) {
        const left = Math.max(image.left, drawer?.right ?? image.left);
        const right = image.left + image.width;
        setZone(right > left ? { rect: { ...image, left, width: right - left }, over } : null);
      }
    };
    const stops = [
      mediaDragStore.subscribe(update),
      effectDragStore.subscribe(update),
      transitionDragStore.subscribe(update),
      graphicDragStore.subscribe(update),
    ];
    return () => {
      for (const stop of stops) stop();
      lifted.current?.element.removeAttribute("data-lifted");
    };
  }, []);

  // La vignette soulevée : une copie de celle du tiroir, posée dans le fantôme une seule fois.
  const carrying = drag !== null;
  useEffect(() => {
    const box = ghost.current;
    const source = lifted.current;
    if (!carrying || !box || !source) return;
    const copy = source.element.cloneNode(true) as HTMLElement;
    copy.removeAttribute("id");
    copy.removeAttribute("data-lifted");
    // Les images de la copie sont déjà décodées : visibles tout de suite (pas de fondu d'arrivée).
    for (const image of copy.querySelectorAll("img")) image.style.opacity = "1";
    const rect = source.element.getBoundingClientRect();
    copy.style.width = `${rect.width}px`;
    box.replaceChildren(copy);
    return () => box.replaceChildren();
  }, [carrying]);

  useEffect(() => {
    const source = lifted.current;
    if (drag && ghost.current && source)
      ghost.current.style.transform = `translate3d(${drag.x - source.dx}px, ${drag.y - source.dy}px, 0)`;
  }, [drag]);

  if (!drag) return null;
  return createPortal(
    <>
      {zone && (
        <div
          aria-hidden
          data-drop-zone
          data-over={zone.over}
          className="drop-zone pointer-events-none fixed z-40 rounded-lg"
          style={zone.rect}
        />
      )}
      {aimed && (
        <div
          aria-hidden
          data-drop-aim
          className="pointer-events-none fixed z-40 rounded-sm outline-2 outline-accent"
          style={aimed}
        />
      )}
      <div
        ref={ghost}
        aria-hidden
        className="drag-lift pointer-events-none fixed top-0 left-0 z-50"
      >
        {/* Rempli par la copie de la vignette (effet ci-dessus). */}
      </div>
    </>,
    document.body,
  );
}
