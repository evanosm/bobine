import { type RefObject, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { runAction } from "../../actions/registry";
import type { PlaybackQuality, Rational } from "../../bindings";
import { HfProbe } from "../../dev/hfProbe/HfProbe";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { rateLabel } from "../../project/clipTiming";
import { compositionRendersStore } from "../../project/compositionRenders";
import { graphicSizesStore } from "../../project/graphicSizes";
import { importWithDialog } from "../../project/importFiles";
import { maskOutlinesStore } from "../../project/maskTools";
import { sequenceEnd } from "../../project/placement";
import { playheadStore, renderScaleStore, usePlayhead, usePlaying } from "../../project/playhead";
import { useShuttleRate } from "../../project/shuttle";
import {
  assetOf,
  closeSource,
  mediaRate,
  rangesOf,
  reopenSource,
  sourceStore,
  useSource,
} from "../../project/source";
import { SAFE_ZONES } from "../../project/textPresets";
import { activeSequence, projectStore, useProject, useSequence } from "../../project/useProject";
import { FLICKS_PER_SECOND, flicksToSeconds, formatTimecode } from "../../time";
import { BobPill } from "../ai/BobPill";
import { registerPickSurface } from "../ai/pick/picker";
import { layerAt, viewerLayers } from "../ai/pick/viewerPick";
import { ExportFrames } from "../export/ExportFrames";
import { exportSessionStore } from "../export/exportSession";
import { ActionItem } from "../ui/ActionItem";
import { Button, IconButton } from "../ui/Button";
import {
  AppendIcon,
  AttachIcon,
  DetachIcon,
  InsertIcon,
  MarkInIcon,
  MarkOutIcon,
  MoreIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  SkipBackIcon,
  SkipForwardIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger, SubMenu } from "../ui/Menu";
import { DrawToolbar } from "./DrawToolbar";
import {
  PLAYBACK_QUALITIES,
  reducedLabel,
  setPlaybackQuality,
  syncPlaybackQuality,
  usePlaybackQuality,
} from "./playbackQuality";
import { SourceScrubber } from "./SourceScrubber";
import { useViewerGestures } from "./useViewerGestures";
import { useViewerRect, useViewerView } from "./useViewerRect";
import { safeZoneStore, ViewerOverlay, viewerSnapStore } from "./ViewerOverlay";
import { frameRect, setViewerZoom, viewerViewStore, ZOOM_STEPS, zoomOf } from "./viewerView";
import { attachViewer, viewerDetachedStore } from "./viewerWindow";
import { WebviewCanvas } from "./WebviewCanvas";
import { useViewerOnWebview } from "./webviewFrames";

/**
 * Viewer de la séquence. La zone `viewer-hole` est volontairement TRANSPARENTE : l'image y
 * est composée par wgpu sous la webview (fond strictement noir, aucune couleur de marque dans
 * le cadre, knowledge/11). Rien d'opaque ne doit la recouvrir.
 */
export function ViewerPanel() {
  const { t } = useTranslation();
  const holeRef = useRef<HTMLDivElement>(null);
  useViewerRect(holeRef);

  // Mode sélection de l'agent (V2) : le calque sous le pointeur, par test de position sur les
  // rectangles de composition (pas sur l'image : le viewer est une surface wgpu).
  useEffect(() => {
    const layers = () => {
      const element = holeRef.current;
      const project = projectStore.get().project;
      const sequence = activeSequence(project);
      // Moniteur source : on regarde un rush, pas la séquence. Viewer détaché : rien à viser ici.
      if (!element || !project || !sequence || sourceStore.get().media) return [];
      if (viewerDetachedStore.get()) return [];
      const box = element.getBoundingClientRect();
      return viewerLayers(
        sequence,
        project.media,
        playheadStore.get().seconds,
        { x: box.left, y: box.top, width: box.width, height: box.height },
        FLICKS_PER_SECOND,
        graphicSizesStore.get(),
        viewerViewStore.get(),
        window.devicePixelRatio,
      );
    };
    return registerPickSurface({
      element: () => holeRef.current,
      pick: (x, y) => {
        const layer = layerAt(layers(), x, y);
        return layer ? { ref: { kind: "layer", clip: layer.clip.id }, rect: layer.rect } : null;
      },
      rectOf: (ref) =>
        ref.kind === "layer" ? (layers().find((l) => l.clip.id === ref.clip)?.rect ?? null) : null,
    });
  }, []);
  const sequence = useSequence();
  const project = useProject();
  const source = useSource();
  // Seul l'état de lecture fait rendre le panneau : la position (chaque image) est lue par le
  // timecode et la barre du média, abonnés à part.
  const playing = usePlaying();
  // Viewer détaché (0.3.3) : l'image est dans une autre fenêtre, le transport reste ici.
  const detached = useStore(viewerDetachedStore);
  const onWebview = useViewerOnWebview();
  // Export sur la scène (0.6.1) : les cadres des formats remplacent l'overlay d'édition.
  const exporting = useStore(exportSessionStore).open;
  useEffect(syncPlaybackQuality, []);
  // Moniteur source (V1) : le viewer montre un média, avec sa cadence et sa durée.
  const sourceAsset = assetOf(project, source.media);
  const sourceSeconds =
    sourceAsset?.info && project
      ? flicksToSeconds(
          sourceAsset.info.kind === "image"
            ? project.settings.still_image_duration
            : sourceAsset.info.duration,
        )
      : 0;
  const fps = sourceAsset ? mediaRate(sourceAsset) : (sequence?.fps ?? { num: 30, den: 1 });
  const duration = sourceAsset
    ? sourceSeconds
    : sequence
      ? flicksToSeconds(sequenceEnd(sequence))
      : 0;
  const hasContent = duration > 0;
  // Image montrée : le rush du moniteur source, sinon la séquence.
  const shownWidth = sourceAsset ? (sourceAsset.info?.width ?? 0) : (sequence?.width ?? 0);
  const shownHeight = sourceAsset ? (sourceAsset.info?.height ?? 0) : (sequence?.height ?? 0);
  const canvas = useMemo(
    () => (shownWidth > 0 && shownHeight > 0 ? { width: shownWidth, height: shownHeight } : null),
    [shownWidth, shownHeight],
  );
  useViewerView(holeRef, canvas);
  useViewerGestures(holeRef, canvas);
  const sourceName = sourceAsset ? (sourceAsset.path.split(/[\\/]/).pop() ?? sourceAsset.path) : "";
  // Dernier rush ouvert : l'onglet « Source » le rouvre depuis la séquence.
  const lastAsset = assetOf(project, source.lastMedia);
  const lastName = lastAsset ? (lastAsset.path.split(/[\\/]/).pop() ?? lastAsset.path) : "";

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      {(sourceAsset || lastAsset) && (
        // Onglets Source / Séquence (knowledge/12, audit du 2026-11-24) : on voit toujours ce
        // que le viewer montre et on bascule d'un clic. Le curseur glisse d'un onglet à l'autre.
        <div className="flex h-8 shrink-0 items-center gap-2 border-b border-border bg-surface px-2 text-sm">
          <div
            role="tablist"
            aria-label={t("viewer.showing")}
            className="relative grid h-6 w-48 shrink-0 grid-cols-2 rounded-md bg-bg p-0.5"
          >
            <span
              aria-hidden
              className={`absolute inset-y-0.5 left-0.5 w-[calc(50%-2px)] rounded-sm bg-pressed transition-transform duration-(--dur-base) ease-(--ease-out) ${sourceAsset ? "translate-x-full" : ""}`}
            />
            <button
              type="button"
              role="tab"
              aria-selected={!sourceAsset}
              onClick={closeSource}
              className="relative z-10 truncate rounded-sm text-2xs font-medium text-fg"
            >
              {t("viewer.sequenceTab")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={sourceAsset != null}
              onClick={reopenSource}
              className="relative z-10 truncate rounded-sm text-2xs font-medium text-fg"
            >
              {t("viewer.sourceBadge")}
            </button>
          </div>
          <span
            className="min-w-0 flex-1 truncate text-fg-muted"
            title={(sourceAsset ?? lastAsset)?.path}
          >
            {sourceAsset ? sourceName : t("viewer.sourceLast", { name: lastName })}
          </span>
        </div>
      )}
      <div className="group/viewer relative min-h-0 flex-1">
        {/* Plan de travail (0.6.2, comme Figma) : le viewer est une toile qui couvre tout le
          panneau, barre de lecture comprise. Le moteur la peint (fond `viewer-surround`, ce qui
          dépasse du cadre atténué) ; aucune bande, aucun masque. Le cadre de la composition
          n'est qu'un liseré. Chaque élément posé dessus (barre, pilule de Bob, chips, mini-barre)
          a son propre fond. `overflow-hidden` : rien ne déborde sur les panneaux voisins. Image
          dessinée par la webview (0.5-G, Linux) : pas de surface dessous, la toile a son fond. */}
        <div className={`absolute inset-0 ${onWebview ? "bg-viewer-surround" : ""}`}>
          {/* `overflow-hidden` : image zoomée, poignées et repères sont découpés au bord de la
            toile, comme l'image wgpu. Les poignées vivent sur toute la toile : on attrape un
            calque qui dépasse du cadre. */}
          <div ref={holeRef} data-viewer-drop className="relative h-full overflow-hidden">
            {onWebview && !detached && <WebviewCanvas container={holeRef} />}
            {hasContent && canvas && !detached && <FrameDecor hole={holeRef} canvas={canvas} />}
            {import.meta.env.DEV && HF_PROBE && hasContent && canvas && !detached && (
              <HfProbeLayer hole={holeRef} canvas={canvas} />
            )}
            {hasContent && !detached && <ReducedQualityBadge />}
            {hasContent && !detached && <CompositionRendersBadge />}
            {/* Poignées, édition directe et zones sûres (V3) : jamais sur un rush. */}
            {hasContent && !sourceAsset && !detached && !exporting && (
              <ViewerOverlay hole={holeRef} />
            )}
            {hasContent && !sourceAsset && !detached && exporting && canvas && (
              <ExportFrames hole={holeRef} canvas={canvas} />
            )}
          </div>
          {/* Viewer détaché : repère OPAQUE sur toute la scène (le moteur ne dessine plus ici, la
            dernière image resterait figée dessous). */}
          {detached && <DetachedNotice />}
          {/* États vides : ils couvrent toute la scène (marge comprise), le moteur n'ayant pas
            encore reçu la couleur du fond tant qu'il n'y a pas d'image. */}
          {!detached && !hasContent && !sourceAsset && (
            <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-viewer-surround">
              <img
                src="/bobine-logo-gradient.svg"
                alt=""
                className="h-16 w-16 opacity-90"
                draggable={false}
              />
              <p className="text-xl font-semibold text-fg">{t("viewer.emptyTitle")}</p>
              <p className="max-w-72 text-center text-sm text-fg-muted">{t("viewer.emptyHint")}</p>
              <Button variant="primary" icon={PlusIcon} onClick={() => void importWithDialog()}>
                {t("media.import")}
              </Button>
            </div>
          )}
          {/* Rush sans image : son seul, ou média encore en analyse. Pas d'écran noir muet. */}
          {!detached && sourceAsset && !canvas && (
            <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-viewer-surround px-4 text-center">
              {sourceAsset.info ? (
                <MusicIcon size={32} className="text-fg-muted" aria-hidden />
              ) : (
                <span
                  aria-hidden
                  className="h-6 w-6 animate-spin rounded-full border-2 border-border-strong border-t-accent"
                />
              )}
              <p className="max-w-full truncate text-sm font-medium text-fg">{sourceName}</p>
              <p className="text-sm text-fg-muted">
                {sourceAsset.info
                  ? `${t("viewer.audioOnly")} · ${formatTimecode(duration, fps)}`
                  : t("viewer.analyzing")}
              </p>
            </div>
          )}
        </div>
        {/* Transport sous l'image, posé sur la toile (« Ajuster » lui laisse sa place, voir
          `FIT_INSET`). Le bandeau ne capte rien ; la barre de lecture et la pilule de Bob ont
          chacune leur fond (`overlay`, ombre flottante). Le reste (zoom, magnétisme, zones
          sûres, qualité) est dans « … ». `@container` : un viewer étroit garde lecture,
          timecode et menu. */}
        <div className="@container pointer-events-none absolute inset-x-0 bottom-0 flex items-center gap-4 px-(--spacing-viewer-inset) pb-4">
          <div className="pointer-events-auto flex min-w-0 items-center gap-1 rounded-xl glass p-1 text-sm shadow-[var(--shadow-float)]">
            {sourceAsset && (
              <span className="flex @max-[24rem]:hidden">
                <IconButton
                  icon={MarkInIcon}
                  label={t("actions.timeline.markIn")}
                  actionId="timeline.markIn"
                  disabled={!sourceAsset.info}
                  onClick={() => runAction("timeline.markIn")}
                />
                <IconButton
                  icon={MarkOutIcon}
                  label={t("actions.timeline.markOut")}
                  actionId="timeline.markOut"
                  disabled={!sourceAsset.info}
                  onClick={() => runAction("timeline.markOut")}
                />
              </span>
            )}
            <span className="flex @max-[17rem]:hidden">
              <IconButton
                icon={SkipBackIcon}
                label={t("actions.playback.previousFrame")}
                actionId="playback.previousFrame"
                disabled={!hasContent}
                onClick={() => runAction("playback.previousFrame")}
              />
            </span>
            <IconButton
              icon={playing ? PauseIcon : PlayIcon}
              label={playing ? t("viewer.pause") : t("viewer.play")}
              actionId="playback.toggle"
              disabled={!hasContent}
              onClick={() => runAction("playback.toggle")}
              className="text-fg"
            />
            <span className="flex @max-[17rem]:hidden">
              <IconButton
                icon={SkipForwardIcon}
                label={t("actions.playback.nextFrame")}
                actionId="playback.nextFrame"
                disabled={!hasContent}
                onClick={() => runAction("playback.nextFrame")}
              />
            </span>
            <PlayheadTimecode fps={fps} duration={hasContent ? duration : 0} />
            <ShuttleBadge />
            {sourceAsset && (
              <span className="flex @max-[24rem]:hidden">
                <IconButton
                  icon={InsertIcon}
                  label={t("actions.media.place")}
                  actionId="media.place"
                  disabled={!sourceAsset.info}
                  onClick={() => runAction("media.place")}
                />
                <IconButton
                  icon={AppendIcon}
                  label={t("actions.media.append")}
                  actionId="media.append"
                  disabled={!sourceAsset.info}
                  onClick={() => runAction("media.append")}
                />
              </span>
            )}
            <ViewerMoreMenu
              hole={holeRef}
              canvas={hasContent ? canvas : null}
              source={sourceAsset != null}
            />
          </div>
          {/* Outils de dessin (masques, formes) : seulement sur la séquence qu'on modifie. */}
          {hasContent && !sourceAsset && !detached && !exporting && (
            <span className="flex @max-[38rem]:hidden">
              <DrawToolbar />
            </span>
          )}
          <div className="pointer-events-none flex min-w-0 flex-1 justify-end @max-[30rem]:hidden">
            <BobPill />
          </div>
        </div>
      </div>
      {sourceAsset && (
        <SourceScrubber
          media={sourceAsset.id}
          fps={fps}
          duration={duration}
          ranges={rangesOf(sourceAsset)}
        />
      )}
    </section>
  );
}

/** Repère sobre du viewer détaché : l'image est ailleurs, « Rattacher » la ramène. */
export function DetachedNotice() {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-viewer-surround px-4 text-center"
    >
      <DetachIcon size={24} className="text-fg-muted" aria-hidden />
      <p className="text-sm font-medium text-fg">{t("viewer.detached.title")}</p>
      <Button variant="secondary" icon={AttachIcon} onClick={attachViewer}>
        {t("viewer.detached.attach")}
      </Button>
    </div>
  );
}

/** Vitesse de la navette JKL (2×, −4×…), à côté du timecode tant qu'elle n'est pas normale. */
function ShuttleBadge() {
  const { t, i18n } = useTranslation();
  const rate = useShuttleRate();
  const playing = usePlaying();
  if (rate === 1 || !playing) return null;
  const label = rateLabel(rate, i18n.language);
  return (
    <span
      // `key` : chaque nouveau palier rejoue la petite entrée, l'œil voit le changement.
      key={rate}
      role="status"
      aria-label={t("viewer.shuttle", { rate: label })}
      className="check-pop tabular mr-1 shrink-0 rounded-sm bg-accent-subtle px-1.5 py-0.5 text-2xs font-medium text-accent"
    >
      {label}
    </span>
  );
}

/** Timecode de la tête de lecture : seul abonné à la position, rendu à chaque image. */
function PlayheadTimecode({ fps, duration }: { fps: Rational; duration: number }) {
  const { seconds } = usePlayhead();
  return (
    <span className="tabular shrink-0 px-2 text-sm text-fg">
      {formatTimecode(seconds, fps)}
      {duration > 0 && (
        // Durée totale (audit du 2026-11-24) : masquée quand le viewer est étroit.
        <span className="text-fg-muted @max-[30rem]:hidden">{` / ${formatTimecode(duration, fps)}`}</span>
      )}
    </span>
  );
}

function useQualityLabel() {
  const { t } = useTranslation();
  return (q: PlaybackQuality) =>
    ({
      auto: t("viewer.quality.auto"),
      full: t("viewer.quality.full"),
      half: t("viewer.quality.half"),
      quarter: t("viewer.quality.quarter"),
    })[q];
}

/**
 * Indicateur discret (0.3) : en Auto, la lecture est allégée (« ½ », « ¼ ») pour rester
 * fluide. Rien à l'arrêt (l'image y est toujours complète) ni si l'utilisateur a choisi ½ ou ¼.
 */
function ReducedQualityBadge() {
  const { t } = useTranslation();
  const scale = useStore(renderScaleStore);
  const quality = usePlaybackQuality();
  const playing = usePlaying();
  const label = quality === "auto" && playing ? reducedLabel(scale) : null;
  if (!label) return null;
  return (
    <span
      role="status"
      title={t("viewer.quality.reduced", { value: label })}
      className="tabular pointer-events-none absolute top-2 right-2 rounded-sm glass px-1.5 text-2xs font-medium text-fg-muted"
    >
      {label}
    </span>
  );
}

/**
 * Compositions HyperFrames en cours de rendu (0.9) : elles n'apparaissent sur l'image qu'une fois
 * rendues, la pastille dit pourquoi elles manquent et quand elles arrivent.
 */
function CompositionRendersBadge() {
  const { t } = useTranslation();
  const { pending, progress } = useStore(compositionRendersStore);
  if (pending === 0) return null;
  const percent = Math.round((progress ?? 0) * 100);
  return (
    <span
      role="status"
      className="tabular pointer-events-none absolute top-2 left-2 rounded-sm glass px-1.5 text-2xs font-medium text-fg-muted"
    >
      {t("viewer.compositionRenders", { percent })}
    </span>
  );
}

/** Actions du registre de la séquence reprises dans « … » (raccourcis affichés). */
/** Lecture de la plage I/O, boucle et plein écran : sur la séquence comme sur un rush. */
const PLAYBACK_ACTIONS = ["playback.playRange", "playback.loop", "view.viewerFullscreen"];

const SEQUENCE_ACTIONS = [
  "timeline.markIn",
  "timeline.markOut",
  "timeline.clearInOut",
  "timeline.addMarker",
];

/**
 * Menu « … » du transport : points d'entrée et de sortie, zoom de l'image, magnétisme du
 * viewer, zones sûres et qualité de l'aperçu. Sur un rush, seuls zoom et qualité s'appliquent.
 */
function ViewerMoreMenu({
  hole,
  canvas,
  source,
}: {
  hole: RefObject<HTMLDivElement | null>;
  canvas: Canvas | null;
  source: boolean;
}) {
  const { t } = useTranslation();
  const quality = usePlaybackQuality();
  const snap = useStore(viewerSnapStore);
  const outlines = useStore(maskOutlinesStore);
  const zone = useStore(safeZoneStore);
  const view = useStore(viewerViewStore);
  const size = useAreaSize(hole);
  const label = useQualityLabel();
  const percent = (zoom: number) => t("viewer.zoom.percent", { value: Math.round(zoom * 100) });
  const current = canvas ? zoomOf(view, size, canvas, window.devicePixelRatio) : 1;
  const detached = useStore(viewerDetachedStore);
  return (
    <Menu>
      <MenuTrigger asChild>
        <IconButton icon={MoreIcon} label={t("viewer.more")} />
      </MenuTrigger>
      <MenuContent align="end">
        {PLAYBACK_ACTIONS.map((id) => (
          <ActionItem key={id} id={id} />
        ))}
        <ActionItem id={detached ? "window.attachViewer" : "window.detachViewer"} />
        <MenuSeparator />
        {!source && (
          <>
            {SEQUENCE_ACTIONS.map((id) => (
              <ActionItem key={id} id={id} />
            ))}
            <MenuSeparator />
          </>
        )}
        {canvas && (
          <SubMenu
            label={`${t("viewer.zoom.title")} · ${view.zoom === null ? t("viewer.zoom.fit") : percent(current)}`}
          >
            <MenuItem checked={view.zoom === null} onSelect={() => setViewerZoom(null)}>
              {t("viewer.zoom.fit")}
            </MenuItem>
            {ZOOM_STEPS.map((z) => (
              <MenuItem
                key={z}
                checked={view.zoom !== null && Math.abs(view.zoom - z) < 1e-3}
                onSelect={() => setViewerZoom(z)}
              >
                {percent(z)}
              </MenuItem>
            ))}
          </SubMenu>
        )}
        {!source && canvas && (
          <MenuItem checked={snap} toggle onSelect={() => viewerSnapStore.set(!snap)}>
            {t("viewer.snappingShort")}
          </MenuItem>
        )}
        {!source && canvas && (
          <MenuItem checked={outlines} toggle onSelect={() => maskOutlinesStore.set(!outlines)}>
            {t("viewer.tools.maskOutlines")}
          </MenuItem>
        )}
        {!source && (
          <SubMenu label={t("viewer.safeZones.label")}>
            <MenuItem checked={zone === null} onSelect={() => safeZoneStore.set(null)}>
              {t("viewer.safeZones.none")}
            </MenuItem>
            {SAFE_ZONES.map((z) => (
              <MenuItem key={z} checked={zone === z} onSelect={() => safeZoneStore.set(z)}>
                {tk(`viewer.safeZones.${z}`)}
              </MenuItem>
            ))}
          </SubMenu>
        )}
        <SubMenu label={`${t("viewer.quality.title")} · ${label(quality)}`}>
          {PLAYBACK_QUALITIES.map((q) => (
            <MenuItem key={q} checked={q === quality} onSelect={() => setPlaybackQuality(q)}>
              {label(q)}
            </MenuItem>
          ))}
        </SubMenu>
      </MenuContent>
    </Menu>
  );
}

type Canvas = { width: number; height: number };

/** Taille du panneau de l'image (pixels CSS), suivie au redimensionnement. */
function useAreaSize(hole: RefObject<HTMLDivElement | null>) {
  const [size, setSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const element = hole.current;
    if (!element) return;
    const observer = new ResizeObserver(() =>
      setSize({ width: element.clientWidth, height: element.clientHeight }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [hole]);
  return size;
}

/**
 * Cadre de la composition (`.viewer-frame`) : un liseré fin au rectangle de `frameRect` (même
 * source que wgpu), au repère de la toile. Le dedans est net, le dehors est atténué par le
 * moteur. Posé dessous les poignées, ne capte aucun clic.
 */
function FrameDecor({ hole, canvas }: { hole: RefObject<HTMLDivElement | null>; canvas: Canvas }) {
  const size = useAreaSize(hole);
  const view = useStore(viewerViewStore);
  if (size.width === 0) return null;
  const rect = frameRect({ x: 0, y: 0, ...size }, canvas, view, window.devicePixelRatio);
  return (
    <div
      aria-hidden
      className="viewer-frame pointer-events-none absolute"
      style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height }}
    />
  );
}

/** Essai 0.9 (lot 1), développement seulement : `VITE_HF_PROBE=<page>` (voir `dev/hfProbe/HfProbe.tsx`). */
const HF_PROBE: string = import.meta.env.VITE_HF_PROBE ?? "";
function HfProbeLayer({
  hole,
  canvas,
}: {
  hole: RefObject<HTMLDivElement | null>;
  canvas: Canvas;
}) {
  const size = useAreaSize(hole);
  return <HfProbe page={HF_PROBE} size={size} canvas={canvas} />;
}
