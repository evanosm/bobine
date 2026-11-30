import {
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Command_Deserialize, Crop, Mask, Sequence, Sizing, Vec2 } from "../../bindings";
import { commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { createStore, newId, useStore } from "../../lib/store";
import { activeCamera, cameraFrame } from "../../project/camera";
import { run } from "../../project/dispatch";
import { useGraphicSizes } from "../../project/graphicSizes";
import {
  type GroupClip,
  isGroup,
  isInside,
  layoutOrder,
  parentGroup,
  pickTarget,
} from "../../project/groups";
import { useLayoutBoxes } from "../../project/layoutBoxes";
import {
  addMaskCommand,
  followFrameAt,
  followSpace,
  frameSpace,
  maskPathAt,
  reshapeMaskCommands,
  type Space,
  setMaskPathCommand,
  takesMasks,
  toBezierPath,
} from "../../project/masks";
import { type Drawn, drawnPath, maskOutlinesStore, viewerToolStore } from "../../project/maskTools";
import { motionAt } from "../../project/motion";
import { type ParentFrame, turnBack } from "../../project/parenting";
import { reshapeSteps } from "../../project/pathEdit";
import { usePausedPlayhead } from "../../project/playhead";
import { type EvaluatedPath, pathAt } from "../../project/shapes";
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
import { trackDrawn, trackRegionStore } from "../ai/trackRegion";
import { addDrawnShape, addPathShape } from "../text/textActions";
import { CrosshairIcon, KeyframeIcon, KeyframeOutlineIcon } from "../ui/icons";
import { isStill, miniBarClip, miniBarPlace, rotateHandleBelow, workSurface } from "./barPlacement";
import { CameraFrame } from "./CameraFrame";
import { ColorPickLayer } from "./ColorPickLayer";
import { CornerPinHandles } from "./CornerPinHandles";
import { openEffectsStore } from "./cornerPin";
import { GroupZones } from "./GroupZones";
import { insertionIndex, insertionLine } from "./layoutZones";
import { MiniBar } from "./MiniBar";
import { MotionPath } from "./MotionPath";
import { PathEditor } from "./PathEditor";
import { PenLayer } from "./PenLayer";
import { autoKeyState } from "./pathGeometry";
import { chooseTool, layerSpace, maskEditStore, penStore, screenPath } from "./pen";
import { ShapeDrawLayer } from "./ShapeDrawLayer";
import {
  angleStep,
  cropFromHandle,
  cropSides,
  HANDLE_UV,
  HANDLES,
  type Handle,
  moveAnchor,
  pastDragThreshold,
  pivotPoint,
  type Rect,
  scaleFromHandle,
  shownMotion,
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

/** Enfant rangé qu'on glisse (0.6-G) : sa place d'insertion, ou hors du groupe. */
type Reorder = {
  clip: Clip;
  group: GroupClip;
  /** Boîte du groupe et des voisins (sans l'enfant), relatives au viewer, dans l'ordre. */
  groupRect: Rect;
  siblings: Rect[];
  row: boolean;
  /** Coin du viewer dans la fenêtre. */
  origin: Point;
  startIndex: number;
  index: number;
  startX: number;
  startY: number;
  moved: boolean;
  out: boolean;
};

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
  /** Taille du calque avant échelle (pixels de séquence) : celle d'un groupe rangé (0.6-G). */
  base: { width: number; height: number };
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
  const layout = useLayoutBoxes();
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
  const pen = useStore(penStore);
  const maskEdit = useStore(maskEditStore);
  const tool = useStore(viewerToolStore);
  const outlines = useStore(maskOutlinesStore);
  const tracking = useStore(trackRegionStore);
  const openEffects = useStore(openEffectsStore);
  const [guides, setGuides] = useState<Guides>(NO_GUIDES);
  const dpr = window.devicePixelRatio;
  const frame = useRef(0);
  // Autolayout (0.6-G) : enfant rangé glissé = réordonné (ligne d'insertion), ou sorti du groupe
  // si on le lâche hors du cadre du groupe.
  const reorder = useRef<Reorder | null>(null);
  const [insertLine, setInsertLine] = useState<Rect | null>(null);
  const lastPointer = useRef<Point>({ x: 0, y: 0 });
  // Mini-barre (Scène) : sa taille mesurée, et le côté de la poignée de rotation, figé pendant
  // un geste (la barre est alors cachée : la poignée ne doit pas sauter sous le pointeur).
  const [barSize, setBarSize] = useState({ width: 220, height: 38 });
  const rotateSide = useRef(false);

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
    layout,
  );
  const selected = layers.find((l) => selection.clips.includes(l.clip.id)) ?? null;
  // Caméra choisie qui filme à la tête de lecture (0.6-C) : son cadre et ses poignées.
  const nowFlicks = secondsToFlicks(snapToFrame(seconds, sequence.fps));
  const camera = activeCamera(sequence, nowFlicks);
  const shownCamera = camera && selection.clips.includes(camera.clip.id) ? camera : null;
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
      base: layer.base,
    };
  };

  const move = (e: ReactPointerEvent) => {
    lastPointer.current = { x: e.clientX, y: e.clientY };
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
    // Lâché sur un groupe rangé (0.6-G) : le calque y entre, à la place du pointeur.
    if (g.kind === "move" && g.dragging) {
      const rect = hole.current?.getBoundingClientRect();
      const into = rect
        ? dropIntoGroup(g.clip, {
            x: lastPointer.current.x - rect.left,
            y: lastPointer.current.y - rect.top,
          })
        : null;
      if (into) {
        void run("history.group", into);
        return;
      }
    }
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
    // Échelle et rotation telles qu'affichées (comportements compris) : l'image reste en place.
    const shown = shownMotion(layer.clip, localTime(layer.clip));
    const start = { position: m.position, anchor: m.anchor };
    anchorGesture.current = {
      clip: layer.clip,
      startX: e.clientX,
      startY: e.clientY,
      fit: layer.fit,
      scale: shown.scale,
      scaleXy: m.scaleXy,
      rotation: shown.rotation,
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
    // Enfant d'un groupe (0.6-G) : le clic prend le groupe, comme Figma ; double-clic = l'enfant.
    const target = pickTarget(shownSequence, hit.clip, selection.clips);
    const picked = layers.find((l) => l.clip.id === target) ?? hit;
    if (!selection.clips.includes(picked.clip.id)) selectClips([picked.clip.id]);
    const group = parentGroup(shownSequence, picked.clip);
    if (
      e.button === 0 &&
      !playing &&
      group?.source.layout &&
      picked.clip.id === hit.clip.id &&
      !picked.clip.props.layout_item?.absolute
    ) {
      startReorder(picked, group, e);
      return;
    }
    begin("move", picked, e);
  };

  const startReorder = (layer: Layer, group: GroupClip, e: ReactPointerEvent) => {
    const rect = hole.current?.getBoundingClientRect();
    const groupLayer = layers.find((l) => l.clip.id === group.id);
    if (!rect || !groupLayer) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const ordered = layoutOrder(shownSequence, group.id);
    const startIndex = ordered.findIndex((c) => c.id === layer.clip.id);
    const siblings = ordered
      .filter((c) => c.id !== layer.clip.id)
      .map((c) => layers.find((l) => l.clip.id === c.id)?.rect)
      .filter((r): r is Rect => r !== undefined);
    reorder.current = {
      clip: layer.clip,
      group,
      groupRect: groupLayer.rect,
      siblings,
      row: group.source.layout?.direction !== "column",
      origin: { x: rect.left, y: rect.top },
      startIndex,
      index: startIndex,
      startX: e.clientX,
      startY: e.clientY,
      moved: false,
      out: false,
    };
  };

  const reorderMove = (e: ReactPointerEvent) => {
    const r = reorder.current;
    if (!r) return;
    if (!r.moved && !pastDragThreshold(e.clientX - r.startX, e.clientY - r.startY)) return;
    r.moved = true;
    const p = { x: e.clientX - r.origin.x, y: e.clientY - r.origin.y };
    const g = r.groupRect;
    const margin = 24;
    r.out =
      p.x < g.x - margin ||
      p.y < g.y - margin ||
      p.x > g.x + g.width + margin ||
      p.y > g.y + g.height + margin;
    r.index = insertionIndex(r.siblings, p, r.row);
    setInsertLine(r.out ? null : insertionLine(r.siblings, r.index, r.row));
  };

  const reorderEnd = () => {
    const r = reorder.current;
    reorder.current = null;
    setInsertLine(null);
    if (!r?.moved) return;
    if (r.out) {
      // Sorti du cadre : l'enfant quitte le groupe et garde sa place à l'écran (sa place dans
      // la mise en page passe dans sa position, puis le repère du groupe dans ses valeurs).
      const slot = layout.offsets.get(r.clip.id) ?? { x: 0, y: 0 };
      const position = r.clip.props.transform.position;
      if (position.type !== "static") return;
      void run("history.ungroup", [
        {
          type: "SetClipProp",
          clip: r.clip.id,
          prop: "position",
          value: { x: (position.value.x ?? 0) + slot.x, y: (position.value.y ?? 0) + slot.y },
        },
        { type: "ClearParent", clips: [r.clip.id] },
      ]);
      return;
    }
    if (r.index !== r.startIndex) {
      void run("history.editLayoutItem", [
        { type: "ReorderLayoutItem", clip: r.clip.id, index: r.index },
      ]);
    }
  };

  /**
   * Un calque lâché sur un groupe rangé (0.6-G) y entre, à la place indiquée par le pointeur :
   * `null` si le pointeur n'est sur aucun groupe qui peut l'accueillir.
   */
  const dropIntoGroup = (clip: Clip, pointer: Point): Command_Deserialize[] | null => {
    const target = layers.find(
      (l) =>
        l.clip.source.type === "group" &&
        l.clip.source.layout &&
        l.clip.id !== clip.props.parent &&
        !isInside(shownSequence, l.clip, clip.id) &&
        pointer.x >= l.rect.x &&
        pointer.x <= l.rect.x + l.rect.width &&
        pointer.y >= l.rect.y &&
        pointer.y <= l.rect.y + l.rect.height,
    );
    if (target?.clip.source.type !== "group") return null;
    if ((clip.props.parent ?? null) !== (target.clip.props.parent ?? null) && clip.props.parent)
      return null;
    const row = target.clip.source.layout?.direction !== "column";
    const siblings = layoutOrder(shownSequence, target.clip.id)
      .map((c) => layers.find((l) => l.clip.id === c.id)?.rect)
      .filter((r): r is Rect => r !== undefined);
    const index = insertionIndex(siblings, pointer, row);
    const zero: Command_Deserialize[] =
      clip.props.transform.position.type === "static"
        ? [{ type: "SetClipProp", clip: clip.id, prop: "position", value: { x: 0, y: 0 } }]
        : [];
    return [
      { type: "SetParent", clips: [clip.id], parent: target.clip.id, at: null },
      ...zero,
      { type: "ReorderLayoutItem", clip: clip.id, index },
    ];
  };

  const doubleClick = (e: ReactMouseEvent<HTMLDivElement>) => {
    const rect = hole.current?.getBoundingClientRect();
    if (!rect) return;
    const hit = layerAt(layers, e.clientX - rect.left, e.clientY - rect.top);
    // Double-clic dans un groupe (0.6-G) : entre dans le groupe, l'enfant touché est pris.
    if (hit && hit.clip.source.type !== "text" && hit.clip.props.parent) {
      selectClips([hit.clip.id]);
      return;
    }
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
  // Mini-barre (Scène, 0.6.1) : sur le seul calque choisi, au-dessus de lui, dans l'image ; hors
  // écriture, recadrage, plume et masque. Pendant un geste elle se cache (sa place est gardée).
  const barClip =
    selected && miniBarClip(sequence, selection.clips, nowFlicks)?.id === selected.clip.id
      ? selected.clip
      : null;
  const barPlace =
    barClip && selected && !editing && !cropMode && !pen && !maskEdit && tool === "select"
      ? miniBarPlace(selected.rect, workSurface(area), barSize)
      : null;
  const gesturing =
    live !== null || anchorLive !== null || cropLive !== null || insertLine !== null;
  // La poignée de rotation passe sous le cadre quand elle sortirait du viewer (calque collé au
  // bord haut, ou tourné vers un bord) ou tomberait sous la mini-barre.
  if (shownBox && !gesturing)
    rotateSide.current = rotateHandleBelow(shownBox, area, barPlace, ROTATE_OFFSET);
  const rotateBelow = rotateSide.current;

  const autoKey = selected
    ? autoKeyState(selected.clip, localTime(selected.clip), sequence.fps)
    : null;

  // --- Point d'ancrage : croix déplaçable ------------------------------------------------
  const anchorLayer = selected && !editing && !cropMode ? selected : null;
  /** L'ancre dans le repère de la séquence (comportements et parents compris, `pivotPoint`). */
  const anchorWorld = (layer: Layer): Point =>
    pivotPoint(
      layer.clip,
      secondsToFlicks(seconds) - layer.clip.timeline_start,
      layer.fit,
      layer.parent,
    );

  // --- Plume, tracés et masques (0.6) -------------------------------------------------
  // Le clip dont on montre les masques : le calque choisi, ou un calque d'effets choisi (sans
  // boîte dans le viewer : ses masques sont dans le repère du cadre).
  const seqSpace = frameSpace(cadre, toScreen);
  const maskClip =
    selected?.clip ??
    sequence.tracks
      .flatMap((track) => track.clips)
      .find((c) => selection.clips.includes(c.id) && c.source.type === "adjustment") ??
    null;
  const spaceOf = (clip: Clip) => {
    if (clip.source.type === "adjustment") return seqSpace;
    const layer = layers.find((l) => l.clip.id === clip.id);
    return layer ? layerSpace(layer) : null;
  };
  const maskSpace = maskClip ? spaceOf(maskClip) : null;
  /** Repère d'un masque : celui du calque, ou celui du clip qu'il suit (nul d'une zone suivie). */
  const spaceOfMask = (mask: Mask): Space | null => {
    if (!maskClip || !mask.parent) return maskSpace;
    const track = sequence.tracks.findIndex((t) => t.clips.some((c) => c.id === maskClip.id));
    const frame = followFrameAt(
      sequence,
      mask.parent,
      nowFlicks,
      cameraFrame(camera, track, maskClip),
    );
    return frame ? followSpace(frame, seqSpace) : maskSpace;
  };
  // Plume sur un calque qui n'est pas à l'image (hors de la tête de lecture) : une forme libre.
  const penMaskClip =
    pen?.kind === "mask"
      ? (sequence.tracks.flatMap((tr) => tr.clips).find((c) => c.id === pen.clip) ?? null)
      : null;
  const penMaskSpace = penMaskClip ? spaceOf(penMaskClip) : null;
  const penSpace = pen ? (penMaskSpace ?? seqSpace) : null;
  const addMask = (clip: string, path: EvaluatedPath) => {
    const id = newId();
    void run("history.addMask", [addMaskCommand(clip, toBezierPath(path), id)]).then((ok) => {
      if (ok) maskEditStore.set({ clip, mask: id });
    });
  };
  const finishPen = (path: EvaluatedPath) => {
    if (penMaskClip && penMaskSpace) addMask(penMaskClip.id, path);
    else void addPathShape(path);
  };
  // Outils de forme de la barre (à la After Effects) : un masque sur le calque choisi qui en
  // prend, sinon une forme. L'outil revient à la sélection une fois la forme posée.
  const drawMaskClip = maskClip && maskSpace && takesMasks(maskClip) ? maskClip : null;
  const finishDraw = (drawn: Drawn) => {
    chooseTool("select");
    if (drawMaskClip) addMask(drawMaskClip.id, drawnPath(drawn));
    else void addDrawnShape(drawn);
  };
  const shownMask =
    maskClip && maskEdit?.clip === maskClip.id
      ? ((maskClip.props.masks ?? []).find((m) => m.id === maskEdit.mask) ?? null)
      : null;
  // Un masque verrouillé ne montre que son contour, comme les autres.
  const editedMask = shownMask && !shownMask.locked ? shownMask : null;
  const freePath =
    selected?.clip.source.type === "shape" && selected.clip.source.geometry.kind === "path"
      ? selected.clip.source.geometry.path
      : null;
  const pathShape = freePath ? selected : null;

  return (
    // biome-ignore lint/a11y/useSemanticElements: surface de gestes posée sur l'image wgpu, pas un formulaire
    <div
      role="group"
      className="absolute inset-0"
      onPointerDown={pointerDown}
      onPointerMove={(e) => {
        move(e);
        reorderMove(e);
        cropMove(e);
        anchorMove(e);
      }}
      onPointerUp={() => {
        end();
        reorderEnd();
        cropUp();
        anchorEnd();
      }}
      onPointerCancel={() => {
        end();
        reorderEnd();
        cropUp();
        anchorEnd();
      }}
      onDoubleClick={doubleClick}
    >
      {zone && <SafeZoneGuide zone={zone} sequence={sequence} cadre={cadre} toScreen={toScreen} />}
      <ColorPickLayer cadre={cadre} />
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
      {selected && !editing && !cropMode && !live && !anchorLive && (
        <MotionPath
          clip={selected.clip}
          fps={sequence.fps}
          parent={selected.parent}
          fit={selected.fit}
          toScreen={toScreen}
          origin={{ x: cadre.x + cadre.width / 2, y: cadre.y + cadre.height / 2 }}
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
            {autoKey && !cropMode && (
              // Auto-key (0.6-A) : le calque est animé, un geste pose une keyframe ; plein quand
              // la tête de lecture est sur une keyframe.
              <span
                role="img"
                aria-label={t(autoKey === "on" ? "viewer.autoKeyHere" : "viewer.autoKey")}
                title={t(autoKey === "on" ? "viewer.autoKeyHere" : "viewer.autoKey")}
                className="pointer-events-auto absolute -top-5 -left-5 flex h-4 w-4 items-center justify-center text-accent"
              >
                {autoKey === "on" ? (
                  <KeyframeIcon size={11} aria-hidden />
                ) : (
                  <KeyframeOutlineIcon size={11} aria-hidden />
                )}
              </span>
            )}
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
      {shownCamera && !editing && (
        <CameraFrame
          camera={shownCamera}
          sequence={sequence}
          cadre={cadre}
          now={nowFlicks}
          local={localTime(shownCamera.clip)}
          fps={sequence.fps}
          onPick={(x, y) => {
            const rect = hole.current?.getBoundingClientRect();
            const hit = rect ? layerAt(layers, x - rect.left, y - rect.top) : null;
            if (hit) selectClips([hit.clip.id]);
          }}
        />
      )}
      {/* Autolayout (0.6-G) : zones d'écart et de marges du groupe rangé sélectionné, ligne
          d'insertion pendant qu'on réordonne un enfant. */}
      {selected && isGroup(selected.clip) && selected.clip.source.layout && !live && !editing && (
        <GroupZones
          group={selected.clip}
          layer={selected}
          items={layoutOrder(shownSequence, selected.clip.id)
            .map((c) => layers.find((l) => l.clip.id === c.id))
            .filter((l): l is Layer => l !== undefined)}
          local={localTime(selected.clip)}
          toScreen={toScreen}
        />
      )}
      {insertLine && (
        <div
          aria-hidden
          className="pointer-events-none absolute rounded-full bg-accent"
          style={{
            left: insertLine.x,
            top: insertLine.y,
            width: insertLine.width,
            height: insertLine.height,
          }}
        />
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
      {/* Masques (0.6) du calque choisi : contours, et points du masque en cours d'édition. */}
      {maskClip &&
        maskSpace &&
        !pen &&
        !live &&
        outlines &&
        (maskClip.props.masks ?? [])
          .filter((m) => m.enabled !== false && m.id !== editedMask?.id)
          .map((m) => (
            <svg
              key={m.id}
              aria-hidden
              className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
            >
              <path
                d={screenPath(maskPathAt(m, localTime(maskClip)), spaceOfMask(m) ?? maskSpace)}
                fill="none"
                className="stroke-accent/60"
                strokeDasharray="4 3"
              />
            </svg>
          ))}
      {maskClip && maskSpace && editedMask && !pen && !live && (
        <PathEditor
          path={maskPathAt(editedMask, localTime(maskClip))}
          space={spaceOfMask(editedMask) ?? maskSpace}
          hole={hole}
          onCommit={(path) =>
            void run("history.editMask", [
              setMaskPathCommand(maskClip.id, editedMask, path, localTime(maskClip)),
            ])
          }
          minPoints={3}
          onReshape={(edit) =>
            void run("history.editMask", reshapeMaskCommands(maskClip.id, editedMask, edit))
          }
        />
      )}
      {/* Effet « coins » ouvert dans l'Inspector : ses quatre poignées (0.6.4). */}
      {selected &&
        !pen &&
        !live &&
        !editing &&
        !cropMode &&
        !editedMask &&
        (selected.clip.props.effects ?? [])
          .filter((e) => e.kind === "corner_pin" && e.enabled && openEffects.has(e.id))
          .map((e) => (
            <CornerPinHandles
              key={e.id}
              layer={selected}
              effect={e}
              space={layerSpace(selected)}
              local={localTime(selected.clip)}
              hole={hole}
            />
          ))}
      {/* Forme libre choisie : ses points et tangentes. */}
      {pathShape && freePath && !editedMask && !pen && !live && !editing && (
        <PathEditor
          path={pathAt(freePath, localTime(pathShape.clip))}
          space={layerSpace(pathShape)}
          hole={hole}
          onCommit={(path) =>
            void run("history.editPath", [
              {
                type: "SetShapePath",
                clip: pathShape.clip.id,
                path: toBezierPath(path),
                time: freePath.type === "keyframed" ? localTime(pathShape.clip) : null,
                easing: null,
              },
            ])
          }
          minPoints={2}
          onReshape={(edit) =>
            void run(
              "history.editPath",
              reshapeSteps(freePath, edit).map(
                (step): Command_Deserialize => ({
                  type: "SetShapePath",
                  clip: pathShape.clip.id,
                  ...step,
                }),
              ),
            )
          }
        />
      )}
      {pen && penSpace && (
        <PenLayer
          space={penSpace}
          hole={hole}
          closedOnly={penMaskSpace !== null}
          onFinish={finishPen}
        />
      )}
      {/* « Suivre une zone » : un cadre tracé sur l'image (pixels de séquence). */}
      {tracking && !pen && !editing && (
        <ShapeDrawLayer
          kind="rectangle"
          space={seqSpace}
          hole={hole}
          onFinish={(drawn) => void trackDrawn(tracking, drawn)}
          onCancel={() => trackRegionStore.set(null)}
        />
      )}
      {tool !== "select" && !tracking && !pen && !editing && (
        <ShapeDrawLayer
          kind={tool}
          space={drawMaskClip && maskSpace ? maskSpace : seqSpace}
          hole={hole}
          onFinish={finishDraw}
        />
      )}
      {/* Au-dessus de tout le reste : la barre reçoit ses clics avant les poignées. */}
      {barClip && barPlace && !gesturing && (
        <MiniBar
          key={barClip.id}
          clip={barClip}
          still={isStill(barClip, project.media)}
          place={barPlace}
          onSize={(size) =>
            setBarSize((current) =>
              current.width === size.width && current.height === size.height ? current : size,
            )
          }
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
      const position = moved
        ? [set("position", t.position.type === "keyframed", g.next.position)]
        : [];
      // Groupe rangé (0.6-G) : ses poignées le passent en taille FIXE (comme Figma), l'échelle
      // ne change pas ; ses enfants se rangent dans la nouvelle boîte.
      const layout = g.clip.source.type === "group" ? g.clip.source.layout : null;
      if (layout) {
        const k = g.next.scale / Math.max(1e-6, g.scale);
        const fixed = (sizing: Sizing | undefined, value: number): Sizing => ({
          ...(sizing ?? { mode: "hug", value: 0 }),
          mode: "fixed",
          value: Math.max(1, Math.round(value * k)),
        });
        return [
          {
            type: "SetAutoLayout",
            group: g.clip.id,
            layout: {
              ...layout,
              width: fixed(layout.width, g.base.width),
              height: fixed(layout.height, g.base.height),
            },
          },
          ...position,
        ];
      }
      return [set("scale", t.scale.type === "keyframed", g.next.scale), ...position];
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
