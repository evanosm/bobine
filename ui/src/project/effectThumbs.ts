import {
  type Clip,
  type Command_Deserialize,
  commands,
  type EffectThumbsRequest_Deserialize,
  type Sequence,
} from "../bindings";
import { createStore } from "../lib/store";
import { selectionStore } from "../state/selection";
import { flicksToSeconds, frameToFlicks, secondsToFrame } from "../time";
import { type EffectTile, tileCommands, videoClipsOf } from "./effects";
import { playheadStore } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Vignettes du panneau Effets (0.5) : chaque effet sur l'image RÉELLE du montage, rendue par le
 * moteur (`render_effect_thumbs`, chemin de l'export) sur une copie du projet. Ici : le choix de
 * l'image, les commandes de chaque vignette et l'abandon d'un rendu périmé.
 */

/** Taille d'une image de vignette (16:9, la séquence la remplit, recadrée au centre). */
export const THUMB_SIZE = { width: 240, height: 135 } as const;

/** Images d'une boucle de mouvement, et images avant que le mouvement commence. */
export const LOOP_FRAMES = 20;
const LEAD_FRAMES = 2;
/** Id de l'effet posé sur la copie du projet (jamais dans le vrai projet). */
const THUMB_EFFECT = "__thumb";

/**
 * Les vignettes qui bougent : une courte boucle, la bande commence à l'image la plus parlante
 * (c'est elle qui reste quand le mouvement est coupé : lecture, mouvement réduit).
 */
const TELLING_FRAME: Partial<Record<EffectTile["kind"], number>> = {
  // Six images de montée après l'attente : le zoom au plus fort.
  punch_in: LEAD_FRAMES + 6,
  shake: 0,
  // Deuxième image d'un flash de deux : à moitié, l'image se voit sous le voile.
  flash: LEAD_FRAMES + 1,
};

/** L'image montrée : les clips qui reçoivent l'effet et l'instant (image de la séquence). */
export type ThumbSource = { clips: Clip[]; frame: number };

/** Clips qui ont des pixels (un nul n'en a pas). */
function pictures(clips: Clip[]): Clip[] {
  return clips.filter((c) => c.source.type !== "null");
}

/**
 * Image source des vignettes. Un clip sélectionné : son image sous la tête de lecture, ou au
 * milieu du clip si la tête est ailleurs. Sans sélection : l'image composée sous la tête de
 * lecture, l'effet sur chaque clip vidéo visible. Rien à l'image : `null` (vignette neutre).
 */
export function thumbSource(
  sequence: Sequence,
  selected: string[],
  playheadSeconds: number,
): ThumbSource | null {
  const fps = sequence.fps;
  const playhead = secondsToFrame(playheadSeconds, fps);
  const [clip] = pictures(videoClipsOf(sequence, selected));
  if (clip) {
    const [first, end] = frameRange(clip, sequence);
    const inside = playhead >= first && playhead < end;
    return { clips: [clip], frame: inside ? playhead : Math.floor((first + end - 1) / 2) };
  }
  const at = frameToFlicks(playhead, fps);
  const under = pictures(
    sequence.tracks
      .filter((t) => t.kind === "video")
      .flatMap((t) => t.clips)
      .filter((c) => c.timeline_start <= at && at < c.timeline_start + c.duration),
  );
  return under.length > 0 ? { clips: under, frame: playhead } : null;
}

/** Images de la séquence couvertes par un clip : [première, fin exclue). */
function frameRange(clip: Clip, sequence: Sequence): [number, number] {
  const first = secondsToFrame(flicksToSeconds(clip.timeline_start), sequence.fps);
  const end = secondsToFrame(flicksToSeconds(clip.timeline_start + clip.duration), sequence.fps);
  return [first, Math.max(first + 1, end)];
}

/** Une vignette à rendre : ses commandes (sur une copie du projet) et ses instants. */
export type ThumbVariant = { commands: Command_Deserialize[]; times: number[] };

/** Les vignettes à rendre, dans l'ordre de `tiles`. */
export function thumbVariants(
  tiles: EffectTile[],
  source: ThumbSource,
  sequence: Sequence,
): ThumbVariant[] {
  const fps = sequence.fps;
  const seconds = (frame: number) => flicksToSeconds(frameToFlicks(frame, fps));
  // La boucle reste dans les clips visés : elle commence au plus tard LOOP_FRAMES avant la fin.
  const ranges = source.clips.map((c) => frameRange(c, sequence));
  const latestStart = Math.max(...ranges.map((r) => r[0]));
  const earliestEnd = Math.min(...ranges.map((r) => r[1]));
  const loopStart = Math.max(latestStart, Math.min(source.frame, earliestEnd - LOOP_FRAMES));
  const motionAt = loopStart + LEAD_FRAMES;

  return tiles.map((tile) => {
    const telling = TELLING_FRAME[tile.kind];
    if (telling === undefined) {
      return {
        commands: tileCommands(tile, source.clips, sequence, seconds(source.frame), THUMB_EFFECT),
        times: [frameToFlicks(source.frame, fps)],
      };
    }
    const commands = tileCommands(tile, source.clips, sequence, seconds(motionAt), THUMB_EFFECT);
    if (tile.kind === "flash") {
      // Le flash part du début du clip : décalé pour tomber dans la boucle.
      for (const clip of pictures(source.clips)) {
        commands.push({
          type: "SetEffect",
          clips: [clip.id],
          effect: THUMB_EFFECT,
          params: { offset: motionAt - frameRange(clip, sequence)[0] },
          options: {},
          enabled: null,
          seed: null,
        });
      }
    }
    const times = Array.from({ length: LOOP_FRAMES }, (_, i) =>
      frameToFlicks(loopStart + ((i + telling) % LOOP_FRAMES), fps),
    );
    return { commands, times };
  });
}

/** Une fonction asynchrone dont seul le dernier appel compte ; `cancel` périme l'appel en cours. */
export type LatestOnly<A, R> = { run: (args: A) => Promise<R | null>; cancel: () => void };

/**
 * Garde seulement le résultat de la DERNIÈRE demande : une réponse arrivée après une demande plus
 * récente, après `cancel`, ou refusée, donne `null` ; l'appelant garde ce qu'il affiche.
 */
export function latestOnly<A, R>(render: (args: A) => Promise<R | null>): LatestOnly<A, R> {
  let latest = 0;
  return {
    run: async (args) => {
      latest += 1;
      const mine = latest;
      try {
        const result = await render(args);
        return mine === latest ? result : null;
      } catch {
        return null;
      }
    },
    cancel: () => {
      latest += 1;
    },
  };
}

/** Une vignette rendue : une bande PNG de `frames` images, jouée en `durationMs`. */
export type ThumbImage = { src: string; frames: number; durationMs: number };

/** Images des vignettes par id de vignette ; vide = vignettes neutres. */
export const effectThumbsStore = createStore<Record<string, ThumbImage>>({});

/** Image et clips visés : même clé et même projet, pas de nouveau rendu. */
export function thumbKey(source: ThumbSource | null): string {
  if (!source) return "";
  return `${source.frame}|${source.clips.map((c) => c.id).join(",")}`;
}

/** Débit des rendus : au plus un toutes les 250 ms, avec l'état le plus récent. */
const THROTTLE_MS = 250;

const sheet = latestOnly((request: EffectThumbsRequest_Deserialize) =>
  commands.renderEffectThumbs(request),
);

/**
 * Tient les vignettes à jour tant que le panneau Effets est ouvert : sélection, tête de lecture
 * ou projet changent, une nouvelle planche est demandée (débit limité, jamais pendant la lecture
 * ni quand `paused` le dit). Les images affichées restent jusqu'à l'arrivée des suivantes.
 * Renvoie la fonction qui arrête.
 */
export function startEffectThumbs(tiles: EffectTile[], paused: () => boolean): () => void {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let stopped = false;
  let last: { project: unknown; key: string } | null = null;

  const refresh = async () => {
    if (stopped || paused() || playheadStore.get().playing) return;
    const project = projectStore.get().project;
    const sequence = activeSequence(project);
    const source = sequence
      ? thumbSource(sequence, selectionStore.get().clips, playheadStore.get().seconds)
      : null;
    const key = thumbKey(source);
    if (last && last.project === project && last.key === key) return;
    last = { project, key };
    if (!sequence || !source) {
      sheet.cancel();
      effectThumbsStore.set({});
      return;
    }
    const variants = thumbVariants(tiles, source, sequence);
    const images = await sheet.run({ ...THUMB_SIZE, variants });
    if (!images || stopped) return;
    const frameMs = (1000 * sequence.fps.den) / sequence.fps.num;
    const next: Record<string, ThumbImage> = {};
    tiles.forEach((tile, i) => {
      const png = images[i];
      const frames = variants[i]?.times.length ?? 1;
      if (png) {
        next[tile.id] = {
          src: `data:image/png;base64,${png}`,
          frames,
          durationMs: frames * frameMs,
        };
      }
    });
    effectThumbsStore.set(next);
  };

  const schedule = () => {
    if (timer || stopped) return;
    timer = setTimeout(() => {
      timer = null;
      void refresh();
    }, THROTTLE_MS);
  };
  const stops = [
    projectStore.subscribe(schedule),
    selectionStore.subscribe(schedule),
    playheadStore.subscribe(schedule),
  ];
  void refresh();
  return () => {
    stopped = true;
    if (timer) clearTimeout(timer);
    for (const stop of stops) stop();
    sheet.cancel();
  };
}
