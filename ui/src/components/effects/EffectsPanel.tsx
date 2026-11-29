import { type PointerEvent as ReactPointerEvent, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { runAction } from "../../actions/registry";
import { commands } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore, useStore } from "../../lib/store";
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
import { startEffectThumbs } from "../../project/effectThumbs";
import { playheadStore, seekTo, setPlaying } from "../../project/playhead";
import { activeSequence, projectStore, useSequence } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { flicksToSeconds, loopPeriodMs } from "../../time";
import { Button } from "../ui/Button";
import { DrawerTile } from "../ui/DrawerTile";
import { PlusIcon } from "../ui/icons";
import { PlanThumb } from "../ui/PlanThumb";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import { type Searchable, searchTiles } from "./effectSearch";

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
  const category = useStore(categoryStore);
  // Panneau fermé pendant un aperçu : le viewer et la tête de lecture reviennent.
  useEffect(() => endEffectPreview, []);
  // Vignettes tenues à jour tant que le panneau est ouvert ; pas pendant un aperçu au survol (il
  // déplace la tête de lecture, puis la remet).
  useEffect(() => startEffectThumbs([...EFFECT_TILES, ...LOOK_TILES], () => preview !== null), []);
  const query = useStore(queryStore);
  // Une recherche couvre effets ET looks : on cherche un nom, pas une catégorie.
  const tiles = query.trim()
    ? searchTiles(query, searchEntries())
    : category === "effects"
      ? EFFECT_TILES
      : LOOK_TILES;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 px-panel pb-3">
        <Segmented
          label={t("effects.categories.label")}
          value={category}
          onChange={(value) => categoryStore.set(value)}
          options={[
            { value: "effects", label: t("effects.categories.effects") },
            { value: "looks", label: t("effects.filters") },
          ]}
        />
        <span className="flex-1" />
        <Tooltip label={t("effects.newLayerHint")}>
          <Button
            variant="secondary"
            icon={PlusIcon}
            disabled={disabled}
            onClick={() => runAction("effects.addLayer")}
          >
            {t("effects.newLayer")}
          </Button>
        </Tooltip>
      </div>
      <div className="shrink-0 px-panel pb-3">
        <SearchField
          className="w-full"
          label={t("effects.search")}
          value={query}
          onChange={(value) => queryStore.set(value)}
          onEnter={() => {
            const first = tiles[0];
            if (first && !disabled) applyTileToSelection(first);
          }}
        />
      </div>
      {tiles.length === 0 ? (
        <p className="px-panel pt-2 text-sm text-fg-muted">
          {t("effects.noResult", { query: query.trim() })}
        </p>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-2 content-start gap-x-2.5 gap-y-3 overflow-y-auto px-panel pb-4">
          {tiles.map((tile) => (
            <EffectTileButton key={tile.id} tile={tile} disabled={disabled} />
          ))}
        </div>
      )}
    </div>
  );
}

/** Catégorie affichée, gardée d'une ouverture du tiroir à l'autre (pas sauvegardée). */
const categoryStore = createStore<"effects" | "looks">("effects");
/** Recherche en cours, gardée comme la catégorie. */
const queryStore = createStore("");

/** Nom affiché, nom anglais et mots voisins de chaque vignette (la langue peut changer). */
function searchEntries(): Searchable<EffectTile>[] {
  const english = i18n.getFixedT("en") as unknown as (key: string) => string;
  return [...EFFECT_TILES, ...LOOK_TILES].map((tile) => {
    const key = tileLabelKey(tile);
    const words = `effects.searchWords.${tile.kind}`;
    return {
      item: tile,
      label: tk(key),
      extra: `${english(key)} ${tk(words)} ${english(words)} ${tile.preset ?? tile.kind}`,
    };
  });
}

/** Clips visés par un clic : les clips sélectionnés des pistes vidéo. */
function targets() {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return null;
  return { sequence, clips: videoClipsOf(sequence, selectionStore.get().clips) };
}

/** Le mouvement (zoom, tremblement, flash, grain, glitch) se voit en lecture ; le reste sur une image fixe. */
const MOVING = new Set(["punch_in", "shake", "flash", "grain", "glitch"]);

/**
 * Aperçu au survol (décision 17 de `reflexion-effets.md`) : après un court arrêt du pointeur, le
 * viewer montre l'effet sur le clip sélectionné sans rien écrire dans l'historique. Une image
 * fixe pour un effet d'image (la tête ne bouge pas si elle est déjà sur le clip) ; une courte
 * boucle pour un mouvement. En quittant la vignette, tout revient comme avant.
 */
const PREVIEW_DWELL_MS = 250;
/** Durée visée d'un tour, arrondie à un nombre entier d'images de la séquence (`loopPeriodMs`). */
const PREVIEW_LOOP_SECONDS = 1.5;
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
        state.loop = setInterval(
          () => seekTo(loopFrom),
          loopPeriodMs(found.sequence.fps, PREVIEW_LOOP_SECONDS),
        );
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

/** Clic, Entrée sur une vignette ou dans la recherche : sur les clips sélectionnés. */
function applyTileToSelection(tile: EffectTile): void {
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
}

function EffectTileButton({ tile, disabled }: { tile: EffectTile; disabled: boolean }) {
  const label = tk(tileLabelKey(tile));
  const applyToSelection = () => applyTileToSelection(tile);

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
    <DrawerTile
      label={label}
      thumb={<PlanThumb id={tile.id} />}
      disabled={disabled}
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
    />
  );
}
