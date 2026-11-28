import {
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { newId, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { assetsVersion } from "../../project/mediaAssets";
import { linkGroup, placeMediaBatch } from "../../project/placement";
import { playheadStore, seekTo } from "../../project/playhead";
import { useProposal } from "../../project/proposal";
import { closeSource, sourceStore } from "../../project/source";
import { activeSequence, projectStore, useProject } from "../../project/useProject";
import { mediaDragStore } from "../../state/mediaDrag";
import { selectClips, useSelection } from "../../state/selection";
import { resolvedThemeStore } from "../../styles/theme";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { SequenceTabs } from "../composition/SequenceTabs";
import { RenderProgress } from "../export/RenderProgress";
import { BandProposal } from "./BandProposal";
import {
  BAND_PAD,
  bandDuration,
  bandHit,
  bandLayout,
  bandTime,
  bandX,
  filmstrip,
  pillRects,
  titlePills,
  voiceParts,
} from "./band";
import { drawBand } from "./bandDraw";
import { readPalette } from "./draw";
import { markLanded } from "./landed";
import { ModeSwitch } from "./TimelineModeControls";
import { PlayheadTimecode } from "./TimelineToolbar";
import { graphicLabel, timelineHead } from "./timelineModel";

/** Déplacement (px) sous lequel un appui est un clic (sélection) plutôt qu'un glisser. */
const CLICK_SLOP = 3;

/**
 * La BANDE (Scène, 0.6.1, mode par défaut de la timeline) : toute la séquence sans zoom, les
 * titres en pastilles, la bande d'images du montage, la voix, la tête de lecture. Gestes simples
 * seulement : appuyer ou glisser déplace la tête de lecture, un clic sur une pastille ou un plan
 * choisit ce clip. Le montage précis est dans les Pistes.
 */
export function BandView() {
  const { t } = useTranslation();
  const project = useProject();
  const sequence = activeSequence(project);
  const selection = useSelection();
  const assets = useStore(assetsVersion);
  const theme = useStore(resolvedThemeStore);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `theme` change les variables lues
  const palette = useMemo(() => readPalette(), [theme]);
  const fps = sequence?.fps ?? { num: 30, den: 1 };

  const areaRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const headRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });

  const visual = useMemo(() => {
    const kinds = new Map((project?.media ?? []).map((m) => [m.id, m.info?.kind ?? "video"]));
    return (id: string) => kinds.get(id) !== "audio";
  }, [project]);
  const duration = bandDuration(sequence);
  useBandDrops(canvasRef, duration, size.width);
  const layout = useMemo(() => bandLayout(size.height), [size.height]);
  const plans = useMemo(() => filmstrip(sequence, visual), [sequence, visual]);
  const voice = useMemo(() => voiceParts(sequence), [sequence]);
  const pills = useMemo(() => {
    const canvas = document.createElement("canvas").getContext("2d");
    if (canvas) canvas.font = "600 11.5px Satoshi, sans-serif";
    return pillRects(titlePills(sequence), duration, size.width, graphicLabel, (text) =>
      canvas ? canvas.measureText(text).width : text.length * 6,
    );
  }, [sequence, duration, size.width]);
  const proposal = useProposal();
  const cuts = useMemo(
    () =>
      (proposal?.cuts ?? []).map((c) => ({
        start: flicksToSeconds(c.start),
        end: flicksToSeconds(c.end),
      })),
    [proposal],
  );

  useLayoutEffect(() => {
    const element = areaRef.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      const rect = element.getBoundingClientRect();
      setSize({ width: Math.floor(rect.width), height: Math.floor(rect.height) });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `assets` : une vignette ou une onde arrivée redessine
  useEffect(() => {
    const ctx = canvasRef.current?.getContext("2d");
    if (!ctx || size.width === 0) return;
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawBand(ctx, {
      width: size.width,
      height: size.height,
      layout,
      duration,
      plans,
      pills,
      voice,
      cuts,
      selected: new Set(selection.clips),
      palette,
    });
  }, [size, layout, duration, plans, pills, voice, cuts, selection.clips, palette, assets]);

  // Tête de lecture : déplacée dans le DOM à chaque image, sans re-rendu du panneau.
  const placeHead = useCallback(() => {
    const head = headRef.current;
    if (!head) return;
    head.style.transform = `translateX(${bandX(timelineHead(), duration, size.width)}px)`;
  }, [duration, size.width]);
  useLayoutEffect(() => {
    placeHead();
    const offHead = playheadStore.subscribe(placeHead);
    const offSource = sourceStore.subscribe(placeHead);
    return () => {
      offHead();
      offSource();
    };
  }, [placeHead]);

  const press = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const seekAt = (x: number) => seekTo(snapToFrame(bandTime(x, duration, size.width), fps));
  const local = (e: PointerEvent<HTMLCanvasElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
  const onPointerDown = (e: PointerEvent<HTMLCanvasElement>) => {
    closeSource();
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = local(e);
    press.current = { ...p, moved: false };
    seekAt(p.x);
  };
  const onPointerMove = (e: PointerEvent<HTMLCanvasElement>) => {
    const start = press.current;
    if (!start) return;
    const p = local(e);
    if (Math.abs(p.x - start.x) > CLICK_SLOP) start.moved = true;
    if (start.moved) seekAt(p.x);
  };
  const onPointerUp = (e: PointerEvent<HTMLCanvasElement>) => {
    const start = press.current;
    press.current = null;
    if (!start || start.moved || !sequence) return;
    const p = local(e);
    const hit = bandHit(p.x, p.y, layout, plans, pills, duration, size.width);
    if (hit) selectClips(linkGroup(sequence, hit));
  };

  const dpr = window.devicePixelRatio || 1;
  const stripCenter = layout.strip.y + layout.strip.h / 2 - 16;
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <SequenceTabs />
      <div className="flex h-10 shrink-0 items-center gap-2 px-4 pt-1">
        <PlayheadTimecode fps={fps} />
        <div className="flex-1" />
        <ModeSwitch />
      </div>
      <div ref={areaRef} className="relative min-h-0 flex-1 overflow-hidden">
        {/* biome-ignore lint/a11y/noInteractiveElementToNoninteractiveRole: surface de lecture à la souris, `application` est le rôle ARIA qui la décrit */}
        <canvas
          ref={canvasRef}
          // Cible des fichiers déposés depuis l'OS (`App.tsx`) et des médias glissés.
          data-timeline-drop
          width={Math.max(1, Math.round(size.width * dpr))}
          height={Math.max(1, Math.round(size.height * dpr))}
          style={{ width: size.width, height: size.height }}
          className="block touch-none"
          role="application"
          aria-label={t("timeline.band.a11yLabel")}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={() => {
            press.current = null;
          }}
        />
        <div
          ref={headRef}
          aria-hidden
          className="pointer-events-none absolute left-0 w-0.5 -ml-px rounded-full bg-accent"
          style={{ top: layout.ruler.y + 4, height: layout.wave.y + layout.wave.h - 2 }}
        >
          <span className="absolute -top-1 -left-[5px] size-3 rounded-full bg-accent ring-3 ring-surface" />
        </div>
        <RenderProgress
          width={size.width}
          place={{
            x: (seconds) => bandX(seconds, duration, size.width),
            pillTop: stripCenter,
            dimTop: layout.strip.y,
            dimHeight: layout.wave.y + layout.wave.h - layout.strip.y,
            radius: 12,
            right: size.width - BAND_PAD,
          }}
        />
        <BandProposal
          cuts={cuts}
          x={(seconds) => bandX(seconds, duration, size.width)}
          width={size.width}
          top={stripCenter}
        />
      </div>
    </div>
  );
}

/**
 * Médias lâchés sur la bande (panneau Médias, fichiers de l'OS par `data-timeline-drop`) : posés à
 * l'instant visé, jamais destructif (place prise = nouvelle piste), comme dans les Pistes. Pas de
 * fantôme pendant le glisser : la bande ne fait pas de montage fin.
 */
function useBandDrops(
  canvasRef: RefObject<HTMLCanvasElement | null>,
  duration: number,
  width: number,
) {
  useEffect(
    () =>
      mediaDragStore.subscribe(() => {
        const drag = mediaDragStore.get();
        const box = canvasRef.current?.getBoundingClientRect();
        const project = projectStore.get().project;
        const sequence = activeSequence(project);
        if (!drag?.dropped || !box || !project || !sequence) return;
        if (drag.x < box.left || drag.x > box.right || drag.y < box.top || drag.y > box.bottom)
          return;
        const ids = drag.media.filter((id) => project.media.some((m) => m.id === id && m.info));
        if (ids.length === 0) return;
        const at = snapToFrame(bandTime(drag.x - box.left, duration, width), sequence.fps);
        const batch = placeMediaBatch(project, ids, secondsToFlicks(at), newId);
        const added = batch.commands.flatMap((c) => (c.type === "AddClip" ? [c.id] : []));
        void run(batch.newTrack ? "history.placeNewTrack" : "history.place", batch.commands).then(
          (ok) => {
            if (ok) markLanded(added);
          },
        );
      }),
    [canvasRef, duration, width],
  );
}
