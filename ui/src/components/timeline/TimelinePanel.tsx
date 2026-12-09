import * as ContextMenu from "@radix-ui/react-context-menu";
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ContextRef, MediaKind } from "../../bindings";
import { captureOverlayStore } from "../../dev/captureOverlay";
import { layoutStore } from "../../layout/store";
import { newId, useStore } from "../../lib/store";
import { compositionCacheStore } from "../../project/compositionCache";
import { run } from "../../project/dispatch";
import { importToTimeline } from "../../project/files";
import { refKey, selectKeyframes, useKeyframeSelection } from "../../project/keyframes";
import { assetsVersion } from "../../project/mediaAssets";
import { playheadStore } from "../../project/playhead";
import { activeCommands, aiHighlightStore, useProposal } from "../../project/proposal";
import { sourceStore } from "../../project/source";
import { activeSequence, useProject } from "../../project/useProject";
import { prefsStore } from "../../settings/prefs";
import { selectClips, useSelection } from "../../state/selection";
import { themeVersionStore } from "../../styles/theme";
import { flicksToSeconds } from "../../time";
import { agentStore } from "../ai/agent";
import { BobDoneBar } from "../ai/BobDoneBar";
import { registerPickSurface } from "../ai/pick/picker";
import { pickTimeline, type Rect, timelineRectOf } from "../ai/pick/timelinePick";
import { silenceBusy } from "../ai/silences";
import { SequenceTabs } from "../composition/SequenceTabs";
import { RenderProgress } from "../export/RenderProgress";
import { EasingPopover } from "../keyframes/SelectedEasing";
import { Button } from "../ui/Button";
import { PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../ui/Menu";
import { BandView } from "./BandView";
import { drawPlayhead, drawTimeline, EMPTY_OVERLAY, type Overlay, readPalette } from "./draw";
import {
  buildFolders,
  foldersToOpen,
  hiddenTracks,
  setFoldersOpen,
  takeQuiet,
  useOpenFolders,
} from "./folders";
import { clipEnd, HEADER_WIDTH, layoutRows, RULER_HEIGHT, rowsHeight, timeToX } from "./geometry";
import { LaneCurveOverlay } from "./LaneCurveOverlay";
import { LANDED_MS, landedStore } from "./landed";
import { ProposalFloat } from "./ProposalFloat";
import { plannedFromCommands } from "./proposalPreview";
import { Scrollbar, VerticalScrollbar } from "./Scrollbars";
import { SpeedRampOverlay } from "./SpeedRampOverlay";
import {
  anyClipMoved,
  GLIDE_MS,
  glidedStart,
  SETTLE_MS,
  settleStore,
  snapshotClips,
  startSettle,
} from "./settle";
import { TimelineAnnouncer } from "./TimelineAnnouncer";
import { TimelineMenuContent } from "./TimelineContextMenu";
import { ModeHandle } from "./TimelineModeControls";
import { TimelineToolbar } from "./TimelineToolbar";
import { TrackHeaders } from "./TrackHeaders";
import { useTimelineMode } from "./timelineMode";
import {
  allEmpty,
  baseName,
  currentLanded,
  currentSettle,
  type Drag,
  graphicLabel,
  type MenuTarget,
  timelineHead,
} from "./timelineModel";
import { useTimelineDrops } from "./useTimelineDrops";
import { type TimelineLatest, useTimelineGestures } from "./useTimelineGestures";
import { useTimelineWheel } from "./useTimelineWheel";
import { setView, timelineStore, useTimelineView } from "./viewState";

/** Part du chemin faite à chaque image par la tête de lecture qui glisse (~120 ms à 60 i/s). */
const HEAD_GLIDE_K = 1 - Math.exp(-16.7 / 40);

/**
 * Timeline (knowledge/04), en deux modes (Scène, 0.6.1, `timelineMode.ts`) : la BANDE par défaut
 * (`BandView`, toute la séquence d'un coup d'œil) et les PISTES (montage précis, ci-dessous). La
 * poignée du bord haut passe de l'une à l'autre.
 */
export function TimelinePanel() {
  const mode = useTimelineMode();
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <ModeHandle />
      {mode === "band" ? <BandView /> : <TracksView />}
      {/* Modification de Bob déjà appliquée : bilan et « Annuler », dans les deux modes. */}
      <div className="pointer-events-none absolute inset-x-0 bottom-4 z-30 flex justify-center">
        <BobDoneBar />
      </div>
    </div>
  );
}

/**
 * Mode Pistes. Canvas 2D pour les clips, DOM pour les en-têtes de pistes.
 * Ce module assemble : état et dessin ici ; gestes (`useTimelineGestures`), dépôts
 * (`useTimelineDrops`), molette et pincement (`useTimelineWheel`), barre d'outils
 * (`TimelineToolbar`), clic droit (`TimelineContextMenu`), proposition de l'IA
 * (`ProposalFloat`, hachures dans `draw.ts`).
 */
function TracksView() {
  const { t } = useTranslation();
  const project = useProject();
  const sequence = activeSequence(project);
  const state = useTimelineView();
  const { view, heights, tool, snapping } = state;
  // La tête de lecture change à chaque image pendant la lecture : React ne la lit pas (pas de
  // re-rendu du panneau), elle est lue à la demande (`timelineHead`) et dessinée sur son
  // propre canvas (audit timeline-6).
  const selection = useSelection();
  const assets = useStore(assetsVersion);
  const fps = sequence?.fps ?? { num: 30, den: 1 };

  // Lignes de propriétés (V5) : clips dépliés au chevron ; dans le layout Keyframes, aussi
  // tous les clips sélectionnés.
  const workspace = useStore(layoutStore).active;
  const keySelection = useKeyframeSelection();
  const expandedKey = [
    ...state.expanded,
    ...(workspace === "keyframes" ? selection.clips : []),
  ].join("|");
  const expanded = useMemo(() => new Set(expandedKey ? expandedKey.split("|") : []), [expandedKey]);
  // Dossiers de groupes (0.6.1) : repliés par défaut, ouverts mémorisés par projet.
  const projectId = project?.id ?? null;
  const folders = useMemo(() => buildFolders(sequence), [sequence]);
  const openList = useOpenFolders(projectId);
  const openFolderSet = useMemo(() => new Set(openList), [openList]);
  const rows = useMemo(
    () => layoutRows(sequence, heights, expanded, { folders, open: openFolderSet }),
    [sequence, heights, expanded, folders, openFolderSet],
  );
  // Un enfant choisi ailleurs (viewer, Bob) dans un dossier replié : le dossier s'ouvre. Au
  // changement de sélection seulement : un dossier refermé sur un enfant choisi reste fermé.
  const revealedFor = useRef<string[] | null>(null);
  useEffect(() => {
    if (revealedFor.current === selection.clips) return;
    // Clip choisi juste après sa création (préréglage, Bob) : attendre qu'il arrive du projet.
    const known = new Set(sequence?.tracks.flatMap((t) => t.clips.map((c) => c.id)) ?? []);
    if (!selection.clips.every((id) => known.has(id))) return;
    revealedFor.current = selection.clips;
    if (!projectId || takeQuiet(selection.clips)) return;
    const hidden = hiddenTracks(folders, openFolderSet);
    const heads = foldersToOpen(sequence, folders, hidden, selection.clips);
    if (heads.length > 0) setFoldersOpen(projectId, heads, true);
  }, [selection.clips, sequence, folders, openFolderSet, projectId]);
  const selectedKeys = useMemo(() => new Set(keySelection.map(refKey)), [keySelection]);
  /** Popover d'easing (V5), ancré au point cliqué dans la zone des clips. */
  const [easingAt, setEasingAt] = useState<{ x: number; y: number } | null>(null);
  const media = useMemo(() => {
    const map = new Map<string, { name: string; kind: MediaKind }>();
    for (const asset of project?.media ?? []) {
      map.set(asset.id, { name: baseName(asset.path), kind: asset.info?.kind ?? "video" });
    }
    return map;
  }, [project]);

  const areaRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const headCanvasRef = useRef<HTMLCanvasElement>(null);
  const canvasId = useId();
  /** En-têtes ET canvas : la molette fait défiler les pistes depuis les deux (audit timeline-10). */
  const gridRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const overlay = useRef<Overlay>(EMPTY_OVERLAY);
  const drag = useRef<Drag | null>(null);
  // Relue au changement de thème : le canvas ne suit pas les variables CSS tout seul.
  const theme = useStore(themeVersionStore);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `theme` change les variables lues
  const palette = useMemo(() => readPalette(), [theme]);
  const [renaming, setRenaming] = useState<{ id: string; x: number; label: string } | null>(null);
  /** Élément sous le clic droit : « Demander à l'agent » (V2). */
  const [contextRef, setContextRef] = useState<ContextRef | null>(null);
  /** Poignée de fondu ou transition sous le clic droit (V4). */
  const [menuTarget, setMenuTarget] = useState<MenuTarget>(null);
  /** « Scinder ici » : clip sous le clic droit et instant (arrondi à l'image). */
  const [splitAt, setSplitAt] = useState<{ clip: string; seconds: number } | null>(null);

  // Dernier état connu, lu par les gestionnaires d'événements (sans recréer les callbacks).
  const proposalState = useProposal();
  // Clips qu'un client MCP vient de modifier : même surlignage qu'une proposition.
  const highlighted = useStore(aiHighlightStore);
  const proposal = useMemo(
    () =>
      proposalState || highlighted.length > 0
        ? {
            cuts: (proposalState?.cuts ?? []).map((c) => ({
              start: flicksToSeconds(c.start),
              end: flicksToSeconds(c.end),
            })),
            changed: new Set([...(proposalState?.changed ?? []), ...highlighted]),
            // Clips prévus et coupes prévues, hachurés à leur place (commandes cochées).
            ...plannedFromCommands(
              proposalState ? activeCommands(proposalState) : [],
              sequence,
              project,
            ),
          }
        : null,
    [proposalState, highlighted, sequence, project],
  );
  const latest = useRef<TimelineLatest>({
    sequence,
    rows,
    view,
    selection,
    snapping,
    tool,
    media,
    size,
    proposal,
    showOpacity: state.showOpacity,
    expanded,
    keySelection,
  });
  latest.current = {
    sequence,
    rows,
    view,
    selection,
    snapping,
    tool,
    media,
    size,
    proposal,
    showOpacity: state.showOpacity,
    expanded,
    keySelection,
  };

  // --- Dessin -------------------------------------------------------------------------------
  // Tête de lecture affichée : collée pendant la lecture et le glisser sur la règle ; après un
  // clic ou un saut (flèches, marqueur), elle glisse vers sa place en ~120 ms au lieu de sauter.
  const headShown = useRef<number | null>(null);
  const headFrame = useRef<number | null>(null);
  const drawHead = useCallback(() => {
    const ctx = headCanvasRef.current?.getContext("2d");
    const l = latest.current;
    if (!ctx || l.size.width === 0) return;
    const target = timelineHead();
    const stick =
      headShown.current == null ||
      playheadStore.get().playing ||
      drag.current?.kind === "scrub" ||
      matchMedia("(prefers-reduced-motion: reduce)").matches;
    let shown = stick ? target : (headShown.current ?? target);
    if (!stick) {
      shown += (target - shown) * HEAD_GLIDE_K;
      if (Math.abs(target - shown) * l.view.pxPerSecond < 0.5) shown = target;
      else if (headFrame.current == null)
        headFrame.current = requestAnimationFrame(() => {
          headFrame.current = null;
          drawHeadRef.current();
        });
    }
    headShown.current = shown;
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawPlayhead(ctx, l.size.width, l.size.height, shown, l.view, palette);
  }, [palette]);
  const drawHeadRef = useRef(drawHead);
  drawHeadRef.current = drawHead;

  const draw = useCallback(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    const l = latest.current;
    if (!canvas || !ctx || l.size.width === 0) return;
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawTimeline(ctx, l.size.width, l.size.height, {
      sequence: l.sequence,
      rows: l.rows,
      view: l.view,
      fps: l.sequence?.fps ?? { num: 30, den: 1 },
      selected: new Set(l.selection.clips),
      selectedMarker: l.selection.marker,
      inOut: { in: timelineStore.get().inPoint, out: timelineStore.get().outPoint },
      proposal: l.proposal,
      palette,
      overlay: overlay.current,
      media: l.media,
      graphicLabel,
      settle: currentSettle(),
      landed: currentLanded(),
      selectedTransition: l.selection.transition ?? null,
      selectedGap: l.selection.gap ?? null,
      showOpacity: l.showOpacity,
      expanded: l.expanded,
      selectedKeys: new Set(l.keySelection.map(refKey)),
    });
    drawHead();
  }, [palette, drawHead]);

  const frame = useRef<number | null>(null);
  const requestDraw = useCallback(() => {
    if (frame.current != null) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = null;
      draw();
    });
  }, [draw]);

  // Un changement des préférences d'affichage redessine la timeline.
  useEffect(() => prefsStore.subscribe(requestDraw), [requestDraw]);
  // Images prêtes des compositions HyperFrames : le trait sous leurs clips.
  useEffect(() => compositionCacheStore.subscribe(requestDraw), [requestDraw]);

  // Contour des clips posés : une image par frame pendant `LANDED_MS`, puis plus rien.
  useEffect(
    () =>
      landedStore.subscribe(() => {
        const tick = () => {
          const landed = landedStore.get();
          if (!landed) return;
          if (performance.now() - landed.startedAt >= LANDED_MS) landedStore.set(null);
          else requestAnimationFrame(tick);
          requestDraw();
        };
        if (landedStore.get()) requestAnimationFrame(tick);
      }),
    [requestDraw],
  );

  // Ressort de la suppression des silences (moment n° 3, V0) : une image par frame, 300 ms.
  useEffect(
    () =>
      settleStore.subscribe(() => {
        const tick = () => {
          const settle = settleStore.get();
          if (!settle) return;
          if (performance.now() - settle.startedAt >= settle.durationMs) settleStore.set(null);
          else requestAnimationFrame(tick);
          requestDraw();
        };
        if (settleStore.get()) requestAnimationFrame(tick);
      }),
    [requestDraw],
  );

  // Toute modification qui décale des clips (Suppr qui referme, insertion, ripple, annuler) :
  // ils glissent vers leur place depuis celle AFFICHÉE (audit du 2026-11-24, fluidité).
  const previous = useRef(sequence);
  useEffect(() => {
    const before = previous.current;
    previous.current = sequence;
    if (!before || !sequence || before === sequence || before.id !== sequence.id) return;
    const running = settleStore.get();
    // Ressort des silences (300 ms) lancé pour ce même changement : on le laisse.
    if (running && running.durationMs === SETTLE_MS && performance.now() - running.startedAt < 50)
      return;
    const shown = currentSettle();
    const snapshot = snapshotClips(before, (clip, track) => glidedStart(clip, track, shown));
    if (anyClipMoved(snapshot, sequence)) startSettle(snapshot, GLIDE_MS);
  }, [sequence]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: on redessine à chaque changement de ce qui est affiché
  useEffect(() => {
    requestDraw();
  }, [
    sequence,
    rows,
    view,
    selection,
    assets,
    size,
    media,
    state.inPoint,
    state.outPoint,
    state.showOpacity,
    proposal,
    expanded,
    selectedKeys,
    requestDraw,
  ]);

  useLayoutEffect(() => {
    const element = areaRef.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      const rect = element.getBoundingClientRect();
      setSize({ width: Math.floor(rect.width), height: Math.floor(rect.height) });
      timelineStore.set((s) => ({ ...s, width: Math.floor(rect.width) }));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Mode sélection de l'agent (V2) : la timeline dit ce qui est sous le pointeur et où se
  // trouve un élément (survol d'une puce, curseur de l'agent).
  useEffect(() => {
    const scene = () => {
      const l = latest.current;
      return {
        sequence: l.sequence,
        rows: l.rows,
        view: l.view,
        width: l.size.width,
        height: l.size.height,
      };
    };
    /** Rectangle local → fenêtre, limité à la zone visible du canvas. */
    const toWindow = (rect: Rect, box: DOMRect): Rect | null => {
      const left = Math.max(box.left, box.left + rect.x);
      const top = Math.max(box.top, box.top + rect.y);
      const right = Math.min(box.right, box.left + rect.x + rect.width);
      const bottom = Math.min(box.bottom, box.top + rect.y + rect.height);
      if (right <= left || bottom <= top) return null;
      return { x: left, y: top, width: right - left, height: bottom - top };
    };
    return registerPickSurface({
      element: () => canvasRef.current,
      pick: (x, y, dragFromX) => {
        const box = canvasRef.current?.getBoundingClientRect();
        if (!box) return null;
        const hit = pickTimeline(
          scene(),
          x - box.left,
          y - box.top,
          dragFromX === undefined ? undefined : dragFromX - box.left,
        );
        const rect = hit ? toWindow(hit.rect, box) : null;
        return hit && rect ? { ref: hit.ref, rect } : null;
      },
      rectOf: (ref) => {
        const box = canvasRef.current?.getBoundingClientRect();
        const rect = box ? timelineRectOf(scene(), ref) : null;
        return box && rect ? toWindow(rect, box) : null;
      },
    });
  }, []);

  // Pendant la lecture : seule la tête de lecture est redessinée, et la vue la suit (page
  // suivante quand elle sort), sans re-rendu du panneau à chaque image.
  useEffect(() => {
    const onHead = () => {
      drawHead();
      const l = latest.current;
      const playing = !sourceStore.get().media && playheadStore.get().playing;
      if (!playing || l.size.width === 0) return;
      const seconds = timelineHead();
      const x = timeToX(seconds, l.view);
      if (x > l.size.width * 0.95 || x < 0)
        setView((v) => ({
          ...v,
          scrollX: Math.max(0, seconds - (l.size.width * 0.05) / v.pxPerSecond),
        }));
    };
    const offHead = playheadStore.subscribe(onHead);
    const offSource = sourceStore.subscribe(onHead);
    return () => {
      offHead();
      offSource();
    };
  }, [drawHead]);

  // Échap pendant un geste l'annule (rien n'est envoyé) au lieu de vider la sélection : on
  // écoute en capture, avant les raccourcis, et on arrête l'événement (audit timeline-8).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const d = drag.current;
      if (e.key !== "Escape" || !d) return;
      e.preventDefault();
      e.stopPropagation();
      drag.current = null;
      if (d.kind === "marquee") selectClips(d.base);
      if (d.kind === "keyMarquee") selectKeyframes(d.base);
      overlay.current = EMPTY_OVERLAY;
      requestDraw();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [requestDraw]);

  // Captures (développement) : l'aperçu d'un geste posé par une directive, sans clic.
  useEffect(() => {
    if (!import.meta.env.DEV) return;
    return captureOverlayStore.subscribe(() => {
      overlay.current = captureOverlayStore.get() ?? EMPTY_OVERLAY;
      requestDraw();
    });
  }, [requestDraw]);

  // --- Gestes, dépôts, molette ---------------------------------------------------------------
  const gestures = useTimelineGestures({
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
  });
  useTimelineDrops({
    latest,
    drag,
    overlay,
    canvasRef,
    requestDraw,
    point: gestures.point,
    trackY: gestures.trackY,
    snap: gestures.snap,
    ghost: gestures.ghost,
  });
  useTimelineWheel(gridRef, canvasRef, latest);

  const agentRunning = useStore(agentStore).running;
  // Analyse des silences (VAD, transcript) : plusieurs secondes sur un long média (audit agent-4).
  const silencesRunning = useStore(silenceBusy);
  const duration = sequence
    ? Math.max(...sequence.tracks.flatMap((tr) => tr.clips.map(clipEnd)), 0)
    : 0;

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <SequenceTabs />
      {/* Changer de composition (onglet) : fondu court qui garde le repère. */}
      <div
        key={sequence?.id}
        aria-hidden
        className="composition-veil pointer-events-none absolute inset-x-0 top-9 bottom-0 z-10 bg-surface"
      />
      <TimelineToolbar fps={fps} />
      {(agentRunning || silencesRunning) && <div className="ai-gradient-running h-0.5 shrink-0" />}
      {silencesRunning && (
        <p role="status" className="shrink-0 px-3 py-1 text-2xs text-fg-muted">
          {t("silences.analyzing")}
        </p>
      )}
      <div
        ref={gridRef}
        className="grid min-h-0 flex-1"
        style={{ gridTemplateColumns: `${HEADER_WIDTH}px 1fr` }}
      >
        <div className="relative min-h-0">
          <TrackHeaders rows={rows} />
          <div
            className="absolute top-0 left-0 flex items-center gap-1 px-2"
            style={{ height: RULER_HEIGHT }}
          >
            <Menu>
              <MenuTrigger asChild>
                <button
                  type="button"
                  className="flex h-6 items-center gap-1 rounded-sm px-1.5 text-2xs text-fg-muted hover:bg-surface-raised hover:text-fg"
                >
                  <PlusIcon size={14} aria-hidden />
                  {t("timeline.addTrack")}
                </button>
              </MenuTrigger>
              <MenuContent>
                <MenuItem
                  onSelect={() =>
                    void run("history.addTrack", [
                      {
                        type: "AddTrack",
                        id: newId(),
                        kind: "video",
                        // Au-dessus des autres pistes vidéo : elle passe devant (audit timeline-7).
                        index: Math.max(
                          0,
                          sequence?.tracks.findIndex((tr) => tr.kind === "video") ?? 0,
                        ),
                        name: null,
                      },
                    ])
                  }
                >
                  {t("timeline.videoTrack")}
                </MenuItem>
                <MenuItem
                  onSelect={() =>
                    void run("history.addTrack", [
                      { type: "AddTrack", id: newId(), kind: "audio", index: null, name: null },
                    ])
                  }
                >
                  {t("timeline.audioTrack")}
                </MenuItem>
              </MenuContent>
            </Menu>
          </div>
        </div>
        <ContextMenu.Root>
          <ContextMenu.Trigger asChild>
            <div ref={areaRef} className="relative min-h-0 min-w-0 overflow-hidden">
              <TimelineAnnouncer />
              {/* biome-ignore lint/a11y/noInteractiveElementToNoninteractiveRole: le canvas est une surface de montage à la souris, `application` est le rôle ARIA qui la décrit */}
              <canvas
                ref={canvasRef}
                id={canvasId}
                // Cible des fichiers déposés depuis l'OS (`App.tsx`).
                data-timeline-drop
                width={Math.max(1, Math.round(size.width * (window.devicePixelRatio || 1)))}
                height={Math.max(1, Math.round(size.height * (window.devicePixelRatio || 1)))}
                style={{ width: size.width, height: size.height }}
                className="block touch-none"
                role="application"
                tabIndex={0}
                aria-label={t("timeline.a11yLabel")}
                onPointerDown={gestures.onPointerDown}
                onPointerMove={gestures.onPointerMove}
                onPointerUp={gestures.onPointerUp}
                onPointerCancel={gestures.onPointerUp}
                onPointerLeave={() => {
                  if (
                    !drag.current &&
                    (overlay.current.hoverEdge ||
                      overlay.current.hoverFade ||
                      overlay.current.hoverClip ||
                      overlay.current.hoverTransition ||
                      overlay.current.bladeAt != null)
                  ) {
                    overlay.current = EMPTY_OVERLAY;
                    requestDraw();
                  }
                }}
                onDoubleClick={gestures.onDoubleClick}
                onContextMenu={gestures.onContextMenu}
              />
              <canvas
                ref={headCanvasRef}
                aria-hidden
                width={Math.max(1, Math.round(size.width * (window.devicePixelRatio || 1)))}
                height={Math.max(1, Math.round(size.height * (window.devicePixelRatio || 1)))}
                style={{ width: size.width, height: size.height }}
                className="pointer-events-none absolute inset-0 block"
              />
              {rows.length > 0 && sequence && allEmpty(sequence) && (
                <div className="pointer-events-none absolute inset-x-0 top-1/2 flex -translate-y-1/2 flex-col items-center gap-2">
                  <p className="text-sm text-fg-muted">{t("timeline.empty")}</p>
                  <Button
                    className="pointer-events-auto"
                    icon={PlusIcon}
                    onClick={() => void importToTimeline()}
                  >
                    {t("media.import")}
                  </Button>
                </div>
              )}
              {/* Rendu en cours (export sur la scène, 0.6.1) : en Pistes, sur la règle et les pistes. */}
              <RenderProgress width={size.width} />
              <SpeedRampOverlay rows={rows} view={view} height={size.height} fps={fps} />
              <LaneCurveOverlay rows={rows} view={view} height={size.height} fps={fps} />
              <Scrollbar width={size.width} duration={duration} controls={canvasId} />
              <VerticalScrollbar
                height={size.height}
                contentHeight={rowsHeight(rows)}
                controls={canvasId}
              />
              <EasingPopover at={easingAt} onClose={() => setEasingAt(null)} />
              {renaming && (
                <input
                  // biome-ignore lint/a11y/noAutofocus: le champ apparaît suite au double-clic de l'utilisateur
                  autoFocus
                  aria-label={t("timeline.markerName")}
                  defaultValue={renaming.label}
                  className="absolute top-1 h-6 w-48 rounded-sm border border-accent bg-bg px-1.5 text-sm text-fg outline-none"
                  style={{ left: Math.max(0, renaming.x + 6) }}
                  onBlur={(e) => {
                    const label = e.target.value.trim();
                    if (label !== renaming.label) {
                      void run("history.renameMarker", [
                        {
                          type: "UpdateMarker",
                          id: renaming.id,
                          time: null,
                          duration: null,
                          label,
                          color: null,
                          resolved: null,
                        },
                      ]);
                    }
                    setRenaming(null);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") e.currentTarget.blur();
                    if (e.key === "Escape") setRenaming(null);
                  }}
                />
              )}
            </div>
          </ContextMenu.Trigger>
          <TimelineMenuContent
            menuTarget={menuTarget}
            splitAt={splitAt}
            contextRef={contextRef}
            sequence={sequence}
            findClip={(id) => gestures.findClip(id)?.[0] ?? null}
          />
        </ContextMenu.Root>
      </div>
      {/* Proposition de l'IA : barre flottante au bas de la timeline (hachures dans le canvas). */}
      <div className="pointer-events-none absolute inset-x-0 bottom-4 z-20 flex justify-center">
        <ProposalFloat fps={fps} />
      </div>
    </div>
  );
}
