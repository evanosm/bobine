import {
  type Clip,
  type Command_Deserialize,
  commands,
  type EffectThumbsRequest_Deserialize,
  type Project,
  type Sequence,
} from "../bindings";
import { createStore } from "../lib/store";
import { selectionStore } from "../state/selection";
import { flicksToSeconds, frameToFlicks, secondsToFrame } from "../time";
import { presetCommand, type StackOwner } from "./effectStack";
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

/**
 * Images au plus dans la bande d'une vignette : le moteur n'en rend pas plus (`MAX_FRAMES` de
 * `effect_thumbs.rs`). Compter plus d'images que la bande n'en a l'étirait et l'accélérait (hotfix 0.6.8).
 */
export const MAX_THUMB_FRAMES = 64;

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
  // Grain et glitch changent à chaque image : la boucle les montre vivants.
  grain: 0,
  glitch: 0,
};

/**
 * Réglages posés sur l'effet de la vignette quand son préréglage du geste ne change rien à l'image
 * (transformer neutre) : sans eux, la vignette serait l'image d'origine.
 */
const SHOWN_SETTINGS: Partial<Record<EffectTile["kind"], Record<string, number>>> = {
  transform: { scale: 80, rotation: -8 },
};

/** Règle l'effet de la vignette (copie du projet seulement). */
function setThumbEffect(clip: string, params: Record<string, number>): Command_Deserialize {
  return {
    type: "SetEffect",
    clips: [clip],
    effect: THUMB_EFFECT,
    params,
    options: {},
    enabled: null,
    seed: null,
  };
}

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
      const commands = tileCommands(
        tile,
        source.clips,
        sequence,
        seconds(source.frame),
        THUMB_EFFECT,
      );
      // Le transformer arrive neutre : la vignette le montre réduit et tourné, rendu par le moteur.
      const shown = SHOWN_SETTINGS[tile.kind];
      if (shown) {
        for (const clip of pictures(source.clips)) {
          commands.push(setThumbEffect(clip.id, shown));
        }
      }
      return { commands, times: [frameToFlicks(source.frame, fps)] };
    }
    const commands = tileCommands(tile, source.clips, sequence, seconds(motionAt), THUMB_EFFECT);
    if (tile.kind === "flash") {
      // Le flash part du début du clip : décalé pour tomber dans la boucle.
      for (const clip of pictures(source.clips)) {
        commands.push(
          setThumbEffect(clip.id, { offset: motionAt - frameRange(clip, sequence)[0] }),
        );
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

/** Une vignette à rendre sur le plan en cours : son id, ses commandes et instants, sa boucle. */
export type PlannedThumb = {
  id: string;
  variant: ThumbVariant;
  /** Durée d'une boucle ; absente = ses images à la cadence de la séquence. */
  durationMs?: number | undefined;
};

/** Les vignettes d'un panneau pour l'état présent ; `key` identique = rien à refaire. */
export type ThumbPlan = { key: string; thumbs: PlannedThumb[] } | null;

/**
 * Tient des vignettes RENDUES PAR LE MOTEUR à jour tant qu'un panneau est ouvert (Effets, tiroirs
 * Texte et Transitions) : sélection, tête de lecture ou projet changent, `plan` dit ce qu'il faut
 * rendre et une nouvelle planche est demandée (débit limité, jamais pendant la lecture ni quand
 * `paused` le dit). Les images affichées restent jusqu'à l'arrivée des suivantes. Renvoie la
 * fonction qui arrête.
 */
export function startPlanThumbs(
  plan: (project: Project, sequence: Sequence) => ThumbPlan,
  paused: () => boolean = () => false,
): () => void {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let stopped = false;
  let last: { project: unknown; key: string } | null = null;

  const refresh = async () => {
    if (stopped || paused() || playheadStore.get().playing) return;
    const project = projectStore.get().project;
    const sequence = activeSequence(project);
    const planned = project && sequence ? plan(project, sequence) : null;
    const key = planned?.key ?? "";
    if (last && last.project === project && last.key === key) return;
    last = { project, key };
    if (!sequence || !planned || planned.thumbs.length === 0) {
      sheet.cancel();
      effectThumbsStore.set({});
      return;
    }
    const variants = planned.thumbs.map((thumb) => thumb.variant);
    const images = await sheet.run({ ...THUMB_SIZE, variants });
    if (!images || stopped) return;
    const frameMs = (1000 * sequence.fps.den) / sequence.fps.num;
    const next: Record<string, ThumbImage> = {};
    planned.thumbs.forEach((thumb, i) => {
      const png = images[i];
      const frames = Math.min(thumb.variant.times.length, MAX_THUMB_FRAMES);
      if (png) {
        next[thumb.id] = {
          src: `data:image/png;base64,${png}`,
          frames,
          durationMs: thumb.durationMs ?? frames * frameMs,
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

/** Vignettes du panneau Effets : chaque effet sur l'image du clip visé (`thumbSource`). */
export function startEffectThumbs(tiles: EffectTile[], paused: () => boolean): () => void {
  return startPlanThumbs((_, sequence) => {
    const source = thumbSource(sequence, selectionStore.get().clips, playheadStore.get().seconds);
    if (!source) return null;
    const variants = thumbVariants(tiles, source, sequence);
    return {
      key: thumbKey(source),
      thumbs: tiles.flatMap((tile, i) => {
        const variant = variants[i];
        return variant ? [{ id: tile.id, variant }] : [];
      }),
    };
  }, paused);
}

/** Id d'une vignette de préréglage d'effet (Inspector) dans `effectThumbsStore`. */
export const presetThumbId = (effect: string, preset: string) => `preset:${effect}:${preset}`;

/**
 * Préréglages des effets ouverts dans l'Inspector (Scène, règle 6) : chaque préréglage posé sur
 * l'effet DÉJÀ dans la pile (copie du projet), l'image sous la tête de lecture. Rien à l'image :
 * pas de planche (vignettes neutres).
 */
export function presetThumbPlan(
  owner: StackOwner,
  effects: { id: string; presets: string[] }[],
  sequence: Sequence,
  selected: string[],
  playheadSeconds: number,
): ThumbPlan {
  const source = thumbSource(sequence, selected, playheadSeconds);
  if (!source || effects.length === 0) return null;
  const time = frameToFlicks(source.frame, sequence.fps);
  const thumbs = effects.flatMap((effect) =>
    effect.presets.map((preset) => ({
      id: presetThumbId(effect.id, preset),
      variant: { commands: [presetCommand(owner, effect.id, preset)], times: [time] },
    })),
  );
  return { key: `${source.frame}:${thumbs.map((t) => t.id).join(",")}`, thumbs };
}
