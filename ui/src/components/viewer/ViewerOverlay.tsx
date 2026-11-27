import {
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Command_Deserialize, Crop, Sequence, Vec2 } from "../../bindings";
import { commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { createStore, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { useGraphicSizes } from "../../project/graphicSizes";
import { motionAt } from "../../project/motion";
import { applyFrame, type ParentFrame, turnBack } from "../../project/parenting";
import { usePausedPlayhead } from "../../project/playhead";
import { type SafeZone, safeZoneMargins } from "../../project/textPresets";
import { useProject, useSequence } from "../../project/useProject";
import { selectClips, useSelection } from "../../state/selection";
import { FLICKS_PER_SECOND, secondsToFlicks, snapToFrame } from "../../time";
import {
  croppedBox,
  frameRect,
  type Layer,
  layerAt,
  numberAt,
  type OrientedBox,
  vecAt,
  viewerLayers,
} from "../ai/pick/viewerPick";
import { CrosshairIcon } from "../ui/icons";
import {
  angleStep,
  cropFromHandle,
  cropSides,
  HANDLE_UV,
  HANDLES,
  type Handle,
  moveAnchor,
  pastDragThreshold,
  type Rect,
  scaleFromHandle,
  snapMove,
  snapTargetsOf,
} from "./transformGesture";
import { viewerViewStore } from "./viewerView";

/**
 * Couche d'édition au-dessus de l'image du viewer (V3) : contour et poignées du calque
 * sélectionné (déplacer, mettre à l'échelle, tourner), double-clic pour écrire dans un texte,
 * repères de zones sûres. Rien d'opaque : l'image est dessinée par wgpu SOUS la webview.
 *
 * Pendant un geste, le viewer montre le résultat sans l'appliquer (`show_in_viewer`) ; au
 * relâchement, UNE transaction part (une étape d'annulation).
 */
export const safeZoneStore = createStore<SafeZone | null>(null);

/** Recadrage par poignées dans le viewer (V4), activé depuis l'Inspector (onglet Cadre). */
export const cropModeStore = createStore(false);

/** Magnétisme du viewer : le calque déplacé se colle aux bords et au centre du cadre et des
 * autres calques. Cmd / Ctrl maintenu pendant le geste le coupe. */
export const viewerSnapStore = createStore(true);

/** Recadrage glissé : la poignée prise, le calque (rectangle orienté, non recadré, en
 * coordonnées de la fenêtre) et le recadrage de départ. */
type CropGesture = {
  handle: Handle;
  clip: Clip;
  box: OrientedBox;
  start: Crop;
};

type Point = { x: number; y: number };

type Gesture = {
  kind: "move" | "scale" | "rotate";
  /** Poignée tirée (redimensionnement). */
  handle: Handle | null;
  /** Rectangle orienté VISIBLE au début du geste (recadrage compris), coordonnées de la fenêtre. */
  box: OrientedBox;
  /** Centre de l'image entière (fenêtre). */
  center: Point;
  /** Boîte englobante au début du geste, relative au viewer (magnétisme). */
  startRect: Rect;
  fit: number;
  anchor: Point;
  scaleXy: Point;
  clip: Clip;
  startX: number;
  startY: number;
  /** Centre du calque à l'écran (pour l'échelle et la rotation). */
  centerX: number;
  centerY: number;
  position: Point;
  scale: number;
  rotation: number;
  /** Dernières valeurs du geste. */
  next: { position: Point; scale: number; rotation: number };
  /** Le pointeur a dépassé le seuil : sous ce seuil, un clic ne transforme rien. */
  dragging: boolean;
  /** Angle du pointeur au dernier mouvement (degrés) : la rotation s'accumule sans saut. */
  lastAngle: number;
  /** Rotation ajoutée depuis le début du geste (degrés). */
  turned: number;
  /** Repère des parents (0.5) : un déplacement à l'écran y est ramené. */
  parent: ParentFrame;
};

/**
 * Geste sur le point d'ancrage d'un calque : l'image reste en place, la position compense.
 */
type AnchorGesture = {
  clip: Clip;
  startX: number;
  startY: number;
  fit: number;
  scale: number;
  scaleXy: Point;
  rotation: number;
  position: Point;
  anchor: Point;
  next: { position: Point; anchor: Point };
  parent: ParentFrame;
};

export function ViewerOverlay({ hole }: { hole: RefObject<HTMLDivElement | null> }) {
  const { t } = useTranslation();
  const project = useProject();
  const sequence = useSequence();
  const selection = useSelection();
  const sizes = useGraphicSizes();
  const { seconds, playing } = usePausedPlayhead();
  const zone = useStore(safeZoneStore);
  const [area, setArea] = useState({ width: 0, height: 0 });
  const [editing, setEditing] = useState<{ clip: Clip; draft: string } | null>(null);
  const gesture = useRef<Gesture | null>(null);
  const [live, setLive] = useState<Gesture["next"] | null>(null);
  const anchorGesture = useRef<AnchorGesture | null>(null);
  const [anchorLive, setAnchorLive] = useState<AnchorGesture["next"] | null>(null);
  const cropMode = useStore(cropModeStore);
  const cropGesture = useRef<CropGesture | null>(null);
  const [cropLive, setCropLive] = useState<Crop | null>(null);
  const view = useStore(viewerViewStore);
  const snapping = useStore(viewerSnapStore);
  const [guides, setGuides] = useState<Guides>(NO_GUIDES);
  const dpr = window.devicePixelRatio;
  const frame = useRef(0);

  useEffect(() => {
    const element = hole.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      setArea({ width: element.clientWidth, height: element.clientHeight });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [hole]);

  // Échap pendant un geste l'abandonne : rien n'est appliqué, aucune étape d'historique.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (!gesture.current && !cropGesture.current && !anchorGesture.current) return;
      e.preventDefault();
      e.stopPropagation();
      // Sans geste en cours, le relâchement suivant ne fait plus rien.
      gesture.current = null;
      cropGesture.current = null;
      anchorGesture.current = null;
      cancelAnimationFrame(frame.current);
      setLive(null);
      setCropLive(null);
      setAnchorLive(null);
      setGuides(NO_GUIDES);
      void commands.showInViewer(null).catch(reportIpcError);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  if (!project || !sequence || area.width === 0) return null;
  const box = { x: 0, y: 0, width: area.width, height: area.height };
  const cadre = frameRect(sequence, box, view, dpr);
  const toScreen = cadre.width / sequence.width;
  // Pendant la lecture, poignées et croix sont masquées : seules les zones sûres restent, sans
  // recalculer les calques à chaque image.
  if (playing)
    return zone ? (
      <SafeZoneGuide zone={zone} sequence={sequence} cadre={cadre} toScreen={toScreen} />
    ) : null;
  const anchoring = anchorLive && anchorGesture.current ? anchorGesture.current : null;
  const shownSequence =
    live && gesture.current
      ? withProps(sequence, gesture.current.clip.id, live)
      : anchorLive && anchoring
        ? withProps(sequence, anchoring.clip.id, anchorLive)
        : sequence;
  const layers = viewerLayers(
    shownSequence,
    project.media,
    seconds,
    box,
    FLICKS_PER_SECOND,
    sizes,
    view,
    dpr,
    new Set(selection.clips),
  );
  const selected = layers.find((l) => selection.clips.includes(l.clip.id)) ?? null;
  const localTime = (clip: Clip) => {
    const at = secondsToFlicks(snapToFrame(seconds, sequence.fps));
    return Math.min(Math.max(0, at - clip.timeline_start), clip.duration);
  };

  /** Rectangle orienté du calque en coordonnées de la fenêtre. */
  const clientBox = (box: OrientedBox): OrientedBox => {
    const rect = hole.current?.getBoundingClientRect();
    return {
      ...box,
      cx: (rect?.left ?? 0) + box.cx,
      cy: (rect?.top ?? 0) + box.cy,
    };
  };

  const begin = (
    kind: Gesture["kind"],
    layer: Layer,
    e: ReactPointerEvent,
    handle: Handle | null = null,
  ) => {
    if (playing || e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    // Cmd / Ctrl sur une poignée : on recadre au lieu de redimensionner.
    if (kind === "scale" && handle && (e.metaKey || e.ctrlKey)) {
      startCrop(handle, layer, e);
      return;
    }
    const clip = layer.clip;
    const local = localTime(clip);
    const values = {
      position: vecAt(clip.props.transform.position, local),
      scale: numberAt(clip.props.transform.scale, local),
      rotation: numberAt(clip.props.transform.rotation, local),
    };
    const box = clientBox(layer.box);
    // Centre de l'image ENTIÈRE : la position et la rotation s'y rapportent (recadrage compris).
    const full = clientBox(layer.fullBox);
    gesture.current = {
      kind,
      handle,
      box,
      center: { x: full.cx, y: full.cy },
      startRect: layer.rect,
      fit: layer.fit,
      anchor: { x: clip.props.transform.anchor?.x ?? 0, y: clip.props.transform.anchor?.y ?? 0 },
      scaleXy: motionAt(clip, local).scaleXy,
      clip,
      startX: e.clientX,
      startY: e.clientY,
      centerX: full.cx,
      centerY: full.cy,
      ...values,
      next: values,
      dragging: false,
      turned: 0,
      lastAngle: (Math.atan2(e.clientY - full.cy, e.clientX - full.cx) * 180) / Math.PI,
      parent: layer.parent,
    };
  };

  const move = (e: ReactPointerEvent) => {
    const g = gesture.current;
    if (!g) return;
    if (!g.dragging) {
      if (!pastDragThreshold(e.clientX - g.startX, e.clientY - g.startY)) return;
      g.dragging = true;
    }
    const next = { ...g.next };
    if (g.kind === "move") {
      let dx = e.clientX - g.startX;
      let dy = e.clientY - g.startY;
      // Magnétisme : bords et centre du cadre et des autres calques (Cmd / Ctrl le coupe).
      if (snapping && !e.metaKey && !e.ctrlKey) {
        const others = layers.filter((l) => l.clip.id !== g.clip.id).map((l) => l.rect);
        const moved = { ...g.startRect, x: g.startRect.x + dx, y: g.startRect.y + dy };
        const snap = snapMove(moved, snapTargetsOf([cadre, ...others]));
        dx += snap.dx;
        dy += snap.dy;
        setGuides({ x: snap.guideX, y: snap.guideY });
      } else {
        setGuides(NO_GUIDES);
      }
      // Enfant d'un parent (0.5) : le déplacement à l'écran passe dans le repère du parent.
      const d = turnBack(g.parent, { x: dx / toScreen, y: dy / toScreen });
      next.position = {
        x: Math.round(g.position.x + d.x),
        y: Math.round(g.position.y + d.y),
      };
    } else if (g.kind === "scale" && g.handle) {
      // Alt / Option : des deux côtés ; sinon le côté opposé reste en place. Relu à chaque
      // mouvement : on peut changer d'avis pendant le geste.
      const scaled = scaleFromHandle({
        box: g.box,
        center: g.center,
        handle: g.handle,
        symmetric: e.altKey,
        pointer: { x: e.clientX, y: e.clientY },
        scale: g.scale,
        position: g.position,
        anchor: g.anchor,
        fit: g.fit,
        toScreen,
        localRotation: g.rotation,
        scaleXy: g.scaleXy,
        parent: g.parent,
      });
      next.scale = scaled.scale;
      next.position = scaled.position;
    } else {
      // Angle accumulé mouvement par mouvement : plusieurs tours possibles, jamais de saut.
      const angle = (Math.atan2(e.clientY - g.centerY, e.clientX - g.centerX) * 180) / Math.PI;
      g.turned += angleStep(g.lastAngle, angle);
      g.lastAngle = angle;
      let rotation = g.rotation + g.turned;
      // Maj : par pas de 15°.
      if (e.shiftKey) rotation = Math.round(rotation / 15) * 15;
      next.rotation = Number(rotation.toFixed(1));
    }
    g.next = next;
    setLive(next);
    // Une prévisualisation par image d'écran au plus.
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({
          label: "",
          origin: "user",
          commands: gestureCommands(g, localTime(g.clip)),
        })
        .catch(reportIpcError);
    });
  };

  const end = () => {
    const g = gesture.current;
    gesture.current = null;
    setLive(null);
    setGuides(NO_GUIDES);
    cancelAnimationFrame(frame.current);
    if (!g) return;
    const list = gestureCommands(g, localTime(g.clip));
    const changed =
      g.next.position.x !== g.position.x ||
      g.next.position.y !== g.position.y ||
      g.next.scale !== g.scale ||
      g.next.rotation !== g.rotation;
    if (changed) void run("history.transform", list);
    else void commands.showInViewer(null).catch(reportIpcError);
  };

  // --- Point d'ancrage d'un calque -------------------------------------------------------
  const beginAnchor = (layer: Layer, e: ReactPointerEvent) => {
    if (playing || e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const m = motionAt(layer.clip, localTime(layer.clip));
    const start = { position: m.position, anchor: m.anchor };
    anchorGesture.current = {
      clip: layer.clip,
      startX: e.clientX,
      startY: e.clientY,
      fit: layer.fit,
      scale: m.scale,
      scaleXy: m.scaleXy,
      rotation: m.rotation,
      ...start,
      next: start,
      parent: layer.parent,
    };
  };

  const anchorMove = (e: ReactPointerEvent) => {
    const g = anchorGesture.current;
    if (!g) return;
    const next = moveAnchor({
      ...g,
      delta: turnBack(g.parent, {
        x: (e.clientX - g.startX) / toScreen,
        y: (e.clientY - g.startY) / toScreen,
      }),
    });
    g.next = next;
    setAnchorLive(next);
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({ label: "", origin: "user", commands: anchorCommands(g) })
        .catch(reportIpcError);
    });
  };

  const anchorEnd = () => {
    const g = anchorGesture.current;
    if (!g) return;
    anchorGesture.current = null;
    setAnchorLive(null);
    cancelAnimationFrame(frame.current);
    const changed = g.next.anchor.x !== g.anchor.x || g.next.anchor.y !== g.anchor.y;
    if (changed) void run("history.moveAnchor", anchorCommands(g));
    else void commands.showInViewer(null).catch(reportIpcError);
  };

  // Clic dans l'image : sélectionne le calque du dessus et commence à le déplacer. Un clic hors
  // de tout calque retire la sélection (poignées masquées pour juger l'image).
  const pointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    const rect = hole.current?.getBoundingClientRect();
    if (!rect) return;
    const hit = layerAt(layers, e.clientX - rect.left, e.clientY - rect.top);
    if (!hit) {
      if (e.button === 0 && selected) selectClips([]);
      return;
    }
    if (!selection.clips.includes(hit.clip.id)) selectClips([hit.clip.id]);
    begin("move", hit, e);
  };

  const doubleClick = (e: ReactMouseEvent<HTMLDivElement>) => {
    const rect = hole.current?.getBoundingClientRect();
    if (!rect) return;
    const hit = layerAt(layers, e.clientX - rect.left, e.clientY - rect.top);
    if (hit?.clip.source.type === "text") {
      selectClips([hit.clip.id]);
      setEditing({ clip: hit.clip, draft: hit.clip.source.text });
    }
  };

  const commitEdit = () => {
    if (!editing) return;
    const source = editing.clip.source;
    if (source.type === "text" && editing.draft !== source.text) {
      void run("history.editText", [
        { type: "SetTextContent", clip: editing.clip.id, text: editing.draft },
      ]);
    }
    setEditing(null);
  };

  const editRect = editing ? layers.find((l) => l.clip.id === editing.clip.id)?.rect : null;
  // Édition directe d'un texte : la police, la taille à l'écran, la couleur et l'alignement du
  // texte réel, pour voir ce qu'on écrit.
  const editStyle = (() => {
    const source = editing?.clip.source;
    if (!editing || source?.type !== "text") return null;
    const style = source.style;
    const scale = numberAt(editing.clip.props.transform.scale, localTime(editing.clip));
    return {
      fontFamily: style.font_family,
      fontWeight: style.font_weight,
      fontStyle: style.italic ? "italic" : "normal",
      fontSize: Math.max(12, (style.font_size ?? 60) * toScreen * scale),
      textAlign: style.align,
      color: style.fill.type === "solid" ? style.fill.color : style.fill.from,
    } as const;
  })();

  // --- Recadrage par poignées (V4) ------------------------------------------------------
  const cropOf = (clip: Clip): Crop =>
    clip.props.crop ?? { left: 0, top: 0, right: 0, bottom: 0, radius: 0 };
  /** Seuls les bords tirés partent dans la commande (les autres restent tels quels). */
  const cropPatch = (g: CropGesture, next: Crop) =>
    Object.fromEntries(cropSides(g.handle).map((side) => [side, next[side]]));
  // Poignée de recadrage (mode recadrage), ou poignée de redimensionnement avec Cmd / Ctrl.
  const startCrop = (handle: Handle, layer: Layer, e: ReactPointerEvent) => {
    if (playing || e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    cropGesture.current = {
      handle,
      clip: layer.clip,
      box: clientBox(layer.fullBox),
      start: cropOf(layer.clip),
    };
  };
  const cropMove = (e: ReactPointerEvent) => {
    const g = cropGesture.current;
    if (!g) return;
    const next = cropFromHandle(g.box, g.handle, { x: e.clientX, y: e.clientY }, g.start);
    setCropLive(next);
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({
          label: "",
          origin: "user",
          commands: [{ type: "SetCrop", clips: [g.clip.id], crop: cropPatch(g, next) }],
        })
        .catch(reportIpcError);
    });
  };
  const cropUp = () => {
    const g = cropGesture.current;
    if (!g) return;
    cropGesture.current = null;
    cancelAnimationFrame(frame.current);
    const next = cropLive;
    setCropLive(null);
    if (!next || cropSides(g.handle).every((side) => next[side] === g.start[side])) {
      void commands.showInViewer(null).catch(reportIpcError);
      return;
    }
    void run("history.crop", [{ type: "SetCrop", clips: [g.clip.id], crop: cropPatch(g, next) }]);
  };
  const shownCrop = selected ? (cropLive ?? cropOf(selected.clip)) : null;
  // Recadrage en cours : le cadre suit le pointeur avant même que la commande parte.
  const shownBox = selected && shownCrop ? croppedBox(selected.fullBox, shownCrop) : null;
  // La poignée de rotation passe sous le cadre quand elle sortirait du viewer (calque collé au
  // bord haut, ou tourné vers un bord).
  const rotateBelow = (() => {
    if (!shownBox) return false;
    const reach = shownBox.height / 2 + ROTATE_OFFSET - 6;
    const r = (shownBox.rotation * Math.PI) / 180;
    const x = shownBox.cx + reach * Math.sin(r);
    const y = shownBox.cy - reach * Math.cos(r);
    const margin = 8;
    return x < margin || y < margin || x > area.width - margin || y > area.height - margin;
  })();

  // --- Point d'ancrage : croix déplaçable ------------------------------------------------
  const anchorLayer = selected && !editing && !cropMode ? selected : null;
  /** L'ancre dans le repère de la séquence : `position + fit·ancre`, passée par les parents (0.5). */
  const anchorWorld = (layer: Layer): Point => {
    const m = motionAt(layer.clip, secondsToFlicks(seconds) - layer.clip.timeline_start);
    return applyFrame(layer.parent, {
      x: m.position.x + layer.fit * m.anchor.x,
      y: m.position.y + layer.fit * m.anchor.y,
    });
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: surface de gestes posée sur l'image wgpu, pas un formulaire
    <div
      role="group"
      className="absolute inset-0"
      onPointerDown={pointerDown}
      onPointerMove={(e) => {
        move(e);
        cropMove(e);
        anchorMove(e);
      }}
      onPointerUp={() => {
        end();
        cropUp();
        anchorEnd();
      }}
      onPointerCancel={() => {
        end();
        cropUp();
        anchorEnd();
      }}
      onDoubleClick={doubleClick}
    >
      {zone && <SafeZoneGuide zone={zone} sequence={sequence} cadre={cadre} toScreen={toScreen} />}
      {/* Repères du magnétisme : la ligne à laquelle le calque s'est collé. */}
      {guides.x !== null && (
        <div
          aria-hidden
          className="pointer-events-none absolute top-0 bottom-0 w-px bg-accent"
          style={{ left: guides.x }}
        />
      )}
      {guides.y !== null && (
        <div
          aria-hidden
          className="pointer-events-none absolute right-0 left-0 h-px bg-accent"
          style={{ top: guides.y }}
        />
      )}
      {selected && shownBox && !editing && !playing && (
        <>
          {/* Pendant un recadrage (ou en mode recadrage) : l'image entière en pointillés, la
              limite au-delà de laquelle le recadrage ne peut pas s'étendre. */}
          {(cropMode || cropLive) && (
            <div
              aria-hidden
              className="pointer-events-none absolute border border-dashed border-accent/60"
              style={orientedStyle(selected.fullBox)}
            />
          )}
          {/* Rectangle orienté de la partie visible : il tourne avec le calque et suit le
              recadrage, poignées comprises. */}
          <div
            className="pointer-events-none absolute border border-accent"
            style={orientedStyle(shownBox)}
          >
            {HANDLES.map((handle) => (
              <span
                key={handle}
                role="presentation"
                title={cropMode ? t("frame.cropHandle") : t("viewer.resizeHint")}
                onPointerDown={(e) =>
                  cropMode ? startCrop(handle, selected, e) : begin("scale", selected, e, handle)
                }
                className={`pointer-events-auto absolute h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-xs border border-accent bg-viewer-handle ${HANDLE_HIT}`}
                style={{
                  left: `${HANDLE_UV[handle][0] * 100}%`,
                  top: `${HANDLE_UV[handle][1] * 100}%`,
                  cursor: resizeCursor(handle, shownBox.rotation),
                }}
              />
            ))}
            {!cropMode && (
              <span
                role="presentation"
                title={t("viewer.rotate")}
                onPointerDown={(e) => begin("rotate", selected, e)}
                className={`pointer-events-auto absolute left-1/2 h-3 w-3 -translate-x-1/2 cursor-grab rounded-full border border-accent bg-viewer-handle ${HANDLE_HIT}`}
                style={rotateBelow ? { bottom: -ROTATE_OFFSET } : { top: -ROTATE_OFFSET }}
              />
            )}
          </div>
        </>
      )}
      {anchorLayer && (
        <CrossHandle
          title={t("viewer.anchorHandle")}
          at={{
            x: cadre.x + cadre.width / 2 + anchorWorld(anchorLayer).x * toScreen,
            y: cadre.y + cadre.height / 2 + anchorWorld(anchorLayer).y * toScreen,
          }}
          onPointerDown={(e) => beginAnchor(anchorLayer, e)}
        />
      )}
      {editing && editRect && (
        <textarea
          // biome-ignore lint/a11y/noAutofocus: on vient de double-cliquer pour écrire ici
          autoFocus
          aria-label={t("text.inspector.content")}
          value={editing.draft}
          onChange={(e) => setEditing({ ...editing, draft: e.target.value })}
          onPointerDown={(e) => e.stopPropagation()}
          onBlur={commitEdit}
          onKeyDown={(e) => {
            e.stopPropagation();
            // Entrée va à la ligne ; Ctrl+Entrée valide.
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
              e.preventDefault();
              commitEdit();
            }
            if (e.key === "Escape") setEditing(null);
          }}
          className={`absolute resize-none rounded-md border border-accent p-2 outline-none ${
            editStyle
              ? "bg-transparent leading-tight"
              : "bg-viewer-chip text-center text-base text-viewer-chip-fg"
          }`}
          style={{
            left: editRect.x,
            top: editRect.y,
            width: Math.max(160, editRect.width),
            height: Math.max(48, editRect.height),
            ...editStyle,
          }}
        />
      )}
    </div>
  );
}

/** Croix déplaçable du viewer (point d'ancrage), centrée sur `at` (relatif au viewer). */
function CrossHandle({
  title,
  at,
  onPointerDown,
}: {
  title: string;
  at: { x: number; y: number };
  onPointerDown: (e: ReactPointerEvent<HTMLSpanElement>) => void;
}) {
  return (
    <span
      role="presentation"
      title={title}
      onPointerDown={onPointerDown}
      className="absolute flex h-6 w-6 -translate-x-1/2 -translate-y-1/2 cursor-move items-center justify-center rounded-full bg-viewer-chip text-accent"
      style={{ left: at.x, top: at.y }}
    >
      <CrosshairIcon size={16} />
    </span>
  );
}

/** Zone de clic élargie d'une poignée (22 px) : le carré visible reste petit. */
const HANDLE_HIT =
  "before:absolute before:-inset-1.5 before:content-[''] transition-[scale] duration-(--dur-fast) ease-(--ease-out) hover:scale-125 active:scale-110";
/** Écart de la poignée de rotation au bord du cadre (px CSS). */
const ROTATE_OFFSET = 22;

type Guides = { x: number | null; y: number | null };
const NO_GUIDES: Guides = { x: null, y: null };

/** Position et rotation CSS d'un rectangle orienté (relatif au viewer). */
function orientedStyle(box: OrientedBox) {
  return {
    left: box.cx - box.width / 2,
    top: box.cy - box.height / 2,
    width: box.width,
    height: box.height,
    transform: `rotate(${box.rotation}deg)`,
  };
}

/** Curseur de redimensionnement d'une poignée, tourné avec le calque (par huitième de tour). */
function resizeCursor(handle: Handle, rotation: number): string {
  const [u, v] = HANDLE_UV[handle];
  const angle = (Math.atan2(v - 0.5, u - 0.5) * 180) / Math.PI + rotation;
  const cursors = ["ew-resize", "nwse-resize", "ns-resize", "nesw-resize"];
  const step = Math.round((((angle % 180) + 180) % 180) / 45) % 4;
  return cursors[step] ?? "move";
}

/** Commandes d'un geste : une valeur fixe, ou un keyframe si la propriété est animée. */
function gestureCommands(g: Gesture, local: number): Command_Deserialize[] {
  const t = g.clip.props.transform;
  const set = (
    prop: "position" | "scale" | "rotation",
    animated: boolean,
    value: number | Vec2,
  ): Command_Deserialize =>
    animated
      ? { type: "SetKeyframe", clip: g.clip.id, prop, time: local, value, easing: null }
      : { type: "SetClipProp", clip: g.clip.id, prop, value };
  switch (g.kind) {
    case "move":
      return [set("position", t.position.type === "keyframed", g.next.position)];
    case "scale": {
      // Le pivot (coin opposé) reste en place : la position suit l'échelle.
      const moved = g.next.position.x !== g.position.x || g.next.position.y !== g.position.y;
      return [
        set("scale", t.scale.type === "keyframed", g.next.scale),
        ...(moved ? [set("position", t.position.type === "keyframed", g.next.position)] : []),
      ];
    }
    case "rotate":
      return [set("rotation", t.rotation.type === "keyframed", g.next.rotation)];
  }
}

/**
 * Commandes d'un geste sur l'ancre : la nouvelle ancre et la position qui compense ; si la
 * position est animée, chaque keyframe de position est décalé de la même valeur.
 */
function anchorCommands(g: AnchorGesture): Command_Deserialize[] {
  const t = g.clip.props.transform;
  const dx = g.next.position.x - g.position.x;
  const dy = g.next.position.y - g.position.y;
  const place: Command_Deserialize[] =
    t.position.type === "keyframed"
      ? t.position.value.map((key) => ({
          type: "SetKeyframe",
          clip: g.clip.id,
          prop: "position",
          time: key.time,
          value: { x: (key.value.x ?? 0) + dx, y: (key.value.y ?? 0) + dy },
          easing: null,
        }))
      : [{ type: "SetClipProp", clip: g.clip.id, prop: "position", value: g.next.position }];
  return [{ type: "SetClipProp", clip: g.clip.id, prop: "anchor", value: g.next.anchor }, ...place];
}

/** La séquence avec les valeurs du geste en cours sur un clip (pour dessiner le contour). */
function withProps(
  sequence: Sequence,
  clipId: string,
  values: { position: Vec2; scale?: number; rotation?: number; anchor?: Vec2 },
): Sequence {
  return {
    ...sequence,
    tracks: sequence.tracks.map((track) => ({
      ...track,
      clips: track.clips.map((clip) =>
        clip.id !== clipId
          ? clip
          : {
              ...clip,
              props: {
                ...clip.props,
                transform: {
                  ...clip.props.transform,
                  position: { type: "static", value: values.position },
                  ...(values.scale !== undefined && {
                    scale: { type: "static", value: values.scale },
                  }),
                  ...(values.rotation !== undefined && {
                    rotation: { type: "static", value: values.rotation },
                  }),
                  ...(values.anchor && { anchor: values.anchor }),
                },
              },
            },
      ),
    })),
  };
}

function SafeZoneGuide({
  zone,
  sequence,
  cadre,
  toScreen,
}: {
  zone: SafeZone;
  sequence: Sequence;
  cadre: { x: number; y: number; width: number; height: number };
  toScreen: number;
}) {
  const m = safeZoneMargins(zone, sequence);
  return (
    <div
      className="pointer-events-none absolute border border-dashed border-white/60"
      style={{
        left: cadre.x + m.left * toScreen,
        top: cadre.y + m.top * toScreen,
        width: cadre.width - (m.left + m.right) * toScreen,
        height: cadre.height - (m.top + m.bottom) * toScreen,
      }}
    />
  );
}
