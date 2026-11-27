import { type PointerEvent as ReactPointerEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { runAction } from "../../actions/registry";
import { commands } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { useStoreSelector } from "../../lib/store";
import { run } from "../../project/dispatch";
import { trackTileCommands } from "../../project/effectLayers";
import {
  applyTile,
  EFFECT_TILES,
  type EffectTile,
  effectDragStore,
  LOOK_TILES,
  tileCommands,
  tileLabelKey,
  videoClipsOf,
} from "../../project/effects";
import { effectThumbsStore, startEffectThumbs, type ThumbImage } from "../../project/effectThumbs";
import { playheadStore, seekTo, setPlaying } from "../../project/playhead";
import { activeSequence, projectStore, useSequence } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { flicksToSeconds } from "../../time";
import { Button } from "../ui/Button";
import { PlusIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";

/**
 * Panneau Effets (0.5, lot E2), dans la bibliothèque à côté de Transitions et sur son modèle :
 * une vignette par effet, qui le montre sur l'image du montage (rendue par le moteur, voir
 * `project/effectThumbs.ts`). On la GLISSE sur un clip de la timeline (événements pointer, pas de
 * drag & drop HTML5 : Tauri l'intercepte sous Windows), ou on clique dessus : elle va sur les clips
 * sélectionnés. Chaque effet arrive avec un préréglage qui marche tout de suite ; on règle ensuite
 * dans l'Inspector. 0.6-F : glissée sur un en-tête de piste ou cliquée quand l'Inspector montre une
 * piste, elle va sur la piste ; « Calque d'effets » pose un calque qui touche tout ce qui est dessous.
 */
export function EffectsPanel() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const disabled = !sequence;
  // Panneau fermé pendant un aperçu : le viewer et la tête de lecture reviennent.
  useEffect(() => endEffectPreview, []);
  // Vignettes tenues à jour tant que le panneau est ouvert ; pas pendant un aperçu au survol (il
  // déplace la tête de lecture, puis la remet).
  useEffect(() => startEffectThumbs([...EFFECT_TILES, ...LOOK_TILES], () => preview !== null), []);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
      <Tooltip label={t("effects.newLayerHint")}>
        <Button
          variant="secondary"
          icon={PlusIcon}
          disabled={disabled}
          className="self-start"
          onClick={() => runAction("effects.addLayer")}
        >
          {t("effects.newLayer")}
        </Button>
      </Tooltip>
      <div className="grid grid-cols-2 gap-2">
        {EFFECT_TILES.map((tile) => (
          <EffectTileButton key={tile.id} tile={tile} disabled={disabled} />
        ))}
      </div>
      <h3 className="pt-2 text-2xs font-semibold text-fg-muted">{t("effects.filters")}</h3>
      <div className="grid grid-cols-2 gap-2">
        {LOOK_TILES.map((tile) => (
          <EffectTileButton key={tile.id} tile={tile} disabled={disabled} />
        ))}
      </div>
    </div>
  );
}

/** Clips visés par un clic : les clips sélectionnés des pistes vidéo. */
function targets() {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return null;
  return { sequence, clips: videoClipsOf(sequence, selectionStore.get().clips) };
}

/** Le mouvement (zoom, tremblement, flash) se voit en lecture ; le reste sur une image fixe. */
const MOVING = new Set(["punch_in", "shake", "flash"]);

/**
 * Aperçu au survol (décision 17 de `reflexion-effets.md`) : après un court arrêt du pointeur, le
 * viewer montre l'effet sur le clip sélectionné sans rien écrire dans l'historique. Une image
 * fixe pour un effet d'image (la tête ne bouge pas si elle est déjà sur le clip) ; une courte
 * boucle pour un mouvement. En quittant la vignette, tout revient comme avant.
 */
const PREVIEW_DWELL_MS = 250;
const PREVIEW_LOOP_MS = 1500;
let preview: {
  dwell: ReturnType<typeof setTimeout>;
  loop: ReturnType<typeof setInterval> | null;
  restore: number | null;
  shown: boolean;
} | null = null;

function startPreview(tile: EffectTile): void {
  endEffectPreview();
  const found = targets();
  const clip = found?.clips[0];
  if (!found || !clip) return;
  const state = {
    restore: null as number | null,
    loop: null as ReturnType<typeof setInterval> | null,
    shown: false,
    dwell: setTimeout(() => {
      const playhead = playheadStore.get();
      if (playhead.playing) return; // on ne coupe pas une lecture en cours
      const start = flicksToSeconds(clip.timeline_start);
      const end = flicksToSeconds(clip.timeline_start + clip.duration);
      const inside = playhead.seconds >= start && playhead.seconds < end;
      const from = inside ? playhead.seconds : start;
      const list = tileCommands(tile, [clip], found.sequence, from, "__preview");
      state.shown = true;
      void commands
        .showInViewer({ label: "", origin: "user", commands: list })
        .catch(() => undefined);
      if (MOVING.has(tile.kind)) {
        state.restore = playhead.seconds;
        // Le flash part du début du clip ; le zoom et le tremblement de la tête de lecture.
        const loopFrom = tile.kind === "flash" ? start : from;
        seekTo(loopFrom);
        setPlaying(true);
        state.loop = setInterval(() => seekTo(loopFrom), PREVIEW_LOOP_MS);
      } else if (!inside) {
        state.restore = playhead.seconds;
        seekTo(from);
      }
    }, PREVIEW_DWELL_MS),
  };
  preview = state;
}

export function endEffectPreview(): void {
  const current = preview;
  preview = null;
  if (!current) return;
  clearTimeout(current.dwell);
  if (current.loop) {
    clearInterval(current.loop);
    setPlaying(false);
  }
  if (current.shown) void commands.showInViewer(null).catch(reportIpcError);
  if (current.restore != null) seekTo(current.restore);
}

function EffectTileButton({ tile, disabled }: { tile: EffectTile; disabled: boolean }) {
  const label = tk(tileLabelKey(tile));

  /** Clic ou Entrée : sur les clips sélectionnés. */
  const applyToSelection = () => {
    endEffectPreview();
    // L'Inspector montre une piste (0.6-F) : l'effet va sur toute la piste.
    const sequence = activeSequence(projectStore.get().project);
    const track = sequence?.tracks.find((t) => t.id === selectionStore.get().track);
    if (track) {
      void run("effects.history.addTrack", trackTileCommands(tile, track));
      return;
    }
    const found = targets();
    if (!found || found.clips.length === 0) {
      notify("info", i18n.t("effects.noClip"));
      return;
    }
    void applyTile(tile, found.clips, found.sequence, playheadStore.get().seconds);
  };

  // Glisser vers la timeline : la position est publiée dans `effectDragStore`, la timeline
  // allume le clip visé et pose l'effet au relâchement.
  const onPointerDown = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (disabled || e.button !== 0) return;
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    endEffectPreview();
    const move = (ev: PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
      dragging = true;
      document.body.style.cursor = "copy";
      effectDragStore.set({ tile, x: ev.clientX, y: ev.clientY, dropped: false });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      document.body.style.cursor = "";
      if (dragging) {
        effectDragStore.set({ tile, x: ev.clientX, y: ev.clientY, dropped: true });
        effectDragStore.set(null);
      } else {
        applyToSelection();
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  return (
    <button
      type="button"
      disabled={disabled}
      aria-label={label}
      onPointerDown={onPointerDown}
      onPointerEnter={() => !disabled && startPreview(tile)}
      onPointerLeave={endEffectPreview}
      onFocus={() => !disabled && startPreview(tile)}
      onBlur={endEffectPreview}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          applyToSelection();
        }
      }}
      className="press flex touch-none flex-col gap-1 rounded-md border border-border bg-surface-raised p-1.5 text-left hover:border-border-strong disabled:opacity-40"
    >
      <EffectThumb id={tile.id} />
      <span className="truncate text-sm text-fg">{label}</span>
    </button>
  );
}

/**
 * L'image d'une vignette. Une nouvelle image se pose AU-DESSUS de l'ancienne, invisible, et
 * apparaît en fondu une fois décodée ; l'ancienne part ensuite : jamais de vignette vide entre
 * deux rendus. Une boucle de mouvement est une bande d'images que le CSS fait défiler.
 */
function EffectThumb({ id }: { id: string }) {
  const image = useStoreSelector(effectThumbsStore, (images) => images[id]);
  const [layers, setLayers] = useState<{ image: ThumbImage; loaded: boolean }[]>([]);
  useEffect(() => {
    setLayers((current) => {
      if (!image) return [];
      if (current.at(-1)?.image === image) return current;
      // L'image affichée (la dernière chargée) reste dessous jusqu'au fondu de la nouvelle.
      return [...current.filter((l) => l.loaded).slice(-1), { image, loaded: false }];
    });
  }, [image]);
  const loaded = (shown: ThumbImage) =>
    setLayers((current) => current.map((l) => (l.image === shown ? { ...l, loaded: true } : l)));
  const faded = (shown: ThumbImage) =>
    setLayers((current) => current.slice(current.findIndex((l) => l.image === shown)));
  return (
    <div className="effect-thumb" aria-hidden>
      {layers.map(({ image: layer, loaded: isLoaded }) => {
        const loop = layer.frames > 1;
        return (
          <img
            key={layer.src}
            src={layer.src}
            alt=""
            draggable={false}
            data-loaded={isLoaded}
            onLoad={() => loaded(layer)}
            onTransitionEnd={() => faded(layer)}
            className={loop ? "effect-thumb-img effect-thumb-loop" : "effect-thumb-img"}
            style={
              loop
                ? {
                    width: `${layer.frames * 100}%`,
                    animationDuration: `${layer.durationMs}ms`,
                    animationTimingFunction: `steps(${layer.frames})`,
                  }
                : undefined
            }
          />
        );
      })}
    </div>
  );
}
