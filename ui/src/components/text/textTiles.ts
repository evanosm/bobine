import type { Command_Deserialize, Project, Sequence } from "../../bindings";
import { MAX_THUMB_FRAMES, type ThumbPlan } from "../../project/effectThumbs";
import { GROUP_PRESETS, type GroupPreset, groupPresetCommands } from "../../project/groupPresets";
import { addShapeCommands, defaultShape, SHAPE_KINDS, type ShapeKind } from "../../project/shapes";
import { TITLE_PRESETS, type TitlePreset } from "../../project/textAnimators";
import type { TitleTemplate } from "../../project/textPresets";
import { activeSequence } from "../../project/useProject";
import {
  flicksToSeconds,
  frameToFlicks,
  loopFrameCount,
  loopTimes,
  secondsToFrame,
} from "../../time";
import { groupSampleTexts, textCommands } from "./textActions";

/**
 * Vignettes du tiroir Texte (Scène, 0.6.1) : ce qu'elles posent, rangé par catégorie, et la
 * planche à faire rendre par le moteur sur le plan en cours (`startPlanThumbs`).
 */
export type TextTile =
  | {
      id: string;
      type: "text";
      template?: TitleTemplate | undefined;
      animation?: TitlePreset | undefined;
    }
  | { id: string; type: "shape"; kind: ShapeKind }
  | { id: string; type: "group"; preset: GroupPreset };

export const TEXT_CATEGORIES = ["titles", "subtitles", "animated"] as const;
export type TextCategory = (typeof TEXT_CATEGORIES)[number];

const text = (template?: TitleTemplate): TextTile => ({
  id: `text:${template ?? "plain"}`,
  type: "text",
  template,
});

export const TEXT_TILES: Record<TextCategory, TextTile[]> = {
  titles: [
    text(),
    text("title"),
    text("lowerThird"),
    text("endScreen"),
    ...GROUP_PRESETS.map((preset): TextTile => ({ id: `group:${preset}`, type: "group", preset })),
  ],
  subtitles: [text("subtitle"), text("caption")],
  // Titres animés (US-8.3) : le modèle « Titre » et son animation, posés en une étape.
  animated: TITLE_PRESETS.map(
    (animation): TextTile => ({
      id: `animated:${animation}`,
      type: "text",
      template: "title",
      animation,
    }),
  ),
};

/** Vignettes de l'onglet Formes (séparé du tiroir Texte le 2026-11-29). */
export const SHAPE_TILES: TextTile[] = SHAPE_KINDS.map(
  (kind): TextTile => ({ id: `shape:${kind}`, type: "shape", kind }),
);

/** Les commandes qui posent la vignette à `seconds` (les mêmes qu'un clic). */
function tileCommands(project: Project, tile: TextTile, seconds: number): Command_Deserialize[] {
  const sequence = activeSequence(project);
  if (tile.type === "text")
    return textCommands(project, seconds, tile.template, tile.animation)?.commands ?? [];
  if (tile.type === "shape" && sequence)
    return addShapeCommands(project, seconds, defaultShape(tile.kind, sequence))?.commands ?? [];
  if (tile.type === "group")
    return groupPresetCommands(project, tile.preset, seconds, groupSampleTexts())?.commands ?? [];
  return [];
}

/**
 * Boucle d'un titre animé : une image par image de séquence (instants espacés de 1/fps, durée =
 * images / fps, calculée par `effectThumbs`). Vise 1,2 s ; la bande entière (l'image posée
 * comprise) tient dans les `MAX_THUMB_FRAMES` que le moteur rend : 1,2 s jusqu'à 50 i/s, un peu
 * plus d'une seconde à 60 i/s.
 */
const ANIMATED_SECONDS = 1.2;
const ANIMATED_MAX_FRAMES = MAX_THUMB_FRAMES - 1;

/**
 * Instants d'un titre animé posé à l'image `start` : l'image où il est posé d'abord (elle reste
 * quand le mouvement est coupé : lecture, mouvement réduit), puis son entrée depuis le début.
 */
export function animatedTimes(start: number, sequence: Pick<Sequence, "fps">): number[] {
  const fps = sequence.fps;
  const count = loopFrameCount(fps, ANIMATED_SECONDS, ANIMATED_MAX_FRAMES);
  return [frameToFlicks(start + count, fps), ...loopTimes(fps, count, start)];
}

/**
 * Planche des vignettes : chaque élément posé à la tête de lecture, rendu par le moteur sur une
 * copie du projet. Rien n'entre dans l'historique. Titres et formes se montrent SEULS (hotfix
 * 2026-11-29) : les pistes vidéo de la copie sont masquées, aucune image du montage derrière.
 */
export function textThumbPlan(
  tiles: TextTile[],
  project: Project,
  sequence: Sequence,
  playheadSeconds: number,
): ThumbPlan {
  const frame = secondsToFrame(playheadSeconds, sequence.fps);
  const at = frameToFlicks(frame, sequence.fps);
  const seconds = flicksToSeconds(at);
  const videoTracks = sequence.tracks
    .filter((t) => t.kind === "video" && !t.muted)
    .map((t) => t.id);
  const thumbs = tiles.flatMap((tile) => {
    const placed = tileCommands(project, tile, seconds);
    if (placed.length === 0) return [];
    // La piste où l'élément est posé (libre à cet instant) reste visible, sinon il serait masqué.
    const used = new Set(
      placed.flatMap((c) => ("track" in c && typeof c.track === "string" ? [c.track] : [])),
    );
    const hide: Command_Deserialize[] = videoTracks
      .filter((id) => !used.has(id))
      .map((track) => ({ type: "SetTrackState", track, muted: true }));
    const commands = [...hide, ...placed];
    const animated = tile.type === "text" && tile.animation !== undefined;
    const times = animated ? animatedTimes(frame, sequence) : [at];
    return [
      {
        id: tile.id,
        variant: { commands, times },
      },
    ];
  });
  return { key: `${frame}`, thumbs };
}
