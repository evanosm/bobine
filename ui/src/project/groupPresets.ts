import raw from "../../../presets/groups.json";
import type { AutoLayout, Command_Deserialize, GroupBackground, Project } from "../bindings";
import { newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { defaultLayout } from "./groups";
import { activeSequence } from "./useProject";

/**
 * Préréglages de groupe (0.6-G) de la bibliothèque, onglet Texte : un groupe rangé avec un ou
 * plusieurs textes, prêts à éditer. Tout en UNE transaction : une piste par texte (au-dessus),
 * la piste du groupe dessous (son fond passe derrière), `AddGroup` puis le fond.
 * Les recettes sont en DONNÉES dans `presets/groups.json` (racine du dépôt), le fichier que lit
 * aussi Bob (`crates/ai/src/presets.rs`, outil `apply_preset`) : tailles en pixels d'une séquence
 * 1080 p, ramenées à la hauteur de la séquence.
 */
export const GROUP_PRESETS = [
  "button",
  "tag",
  "nameTag",
  "placeTag",
  "productTag",
  "counter",
  "checklist",
  "bullets",
  "lowerThird",
] as const;
export type GroupPreset = (typeof GROUP_PRESETS)[number];

type Line = { text: string; size: number; weight: number; delay: number; color?: string };

type Recipe = {
  id: string;
  lines: Line[];
  layout: {
    direction?: "row" | "column";
    align_cross?: "start" | "center" | "end";
    gap?: number;
    padding?: { h: number; v: number };
  };
  background: { color: string; radius: number } | null;
};

const RECIPES = (raw as { presets: Recipe[] }).presets;

const px = (value: number) => ({ type: "static" as const, value });

/** Lignes (clé du texte, taille, graisse, décalage d'entrée), mise en page et fond d'un préréglage. */
function recipe(
  preset: GroupPreset,
  texts: Record<string, string>,
  height: number,
): { lines: Line[]; layout: AutoLayout; background: GroupBackground | null } {
  // Tailles proportionnelles à la hauteur de la séquence (1080 p : 1).
  const k = height / 1080;
  const data = RECIPES.find((r) => r.id === preset);
  const layout = defaultLayout();
  if (!data) return { lines: [], layout, background: null };
  const { direction, align_cross, gap, padding } = data.layout;
  if (direction) layout.direction = direction;
  if (align_cross) layout.align_cross = align_cross;
  if (gap !== undefined) layout.gap = px(Math.round(gap * k));
  if (padding) {
    const h = px(Math.round(padding.h * k));
    const v = px(Math.round(padding.v * k));
    layout.padding = { top: v, right: h, bottom: v, left: h };
  }
  const background: GroupBackground | null = data.background
    ? {
        fill: { type: "solid", color: data.background.color },
        stroke: null,
        corner_radius: px(Math.round(data.background.radius * k)),
      }
    : null;
  return {
    // Révélées une à une (Liste à puces) : la place de chacune est gardée (Réserver).
    lines: data.lines.map((l) => ({ ...l, text: texts[l.text] ?? "", size: l.size * k })),
    layout,
    background,
  };
}

export function groupPresetCommands(
  project: Project,
  preset: GroupPreset,
  seconds: number,
  texts: Record<string, string>,
): { commands: Command_Deserialize[]; group: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const at = secondsToFlicks(snapToFrame(Math.max(0, seconds), sequence.fps));
  const duration = project.settings.still_image_duration;
  const { lines, layout, background } = recipe(preset, texts, sequence.height);
  const group = newId();
  const groupTrack = newId();
  const commands: Command_Deserialize[] = [
    { type: "AddTrack", id: groupTrack, kind: "video", index: 0, name: null },
  ];
  const clips: string[] = [];
  for (const line of lines) {
    const track = newId();
    const id = newId();
    const delay = secondsToFlicks(snapToFrame(line.delay, sequence.fps));
    commands.push(
      { type: "AddTrack", id: track, kind: "video", index: 0, name: null },
      {
        type: "AddTextClip",
        id,
        track,
        at: at + delay,
        duration: duration - delay,
        text: line.text,
        style: {
          font_size: Math.round(line.size),
          font_weight: line.weight,
          ...(line.color ? { fill: { type: "solid" as const, color: line.color } } : {}),
        },
        position: null,
        mode: null,
      },
    );
    clips.push(id);
  }
  commands.push({ type: "AddGroup", id: group, track: groupTrack, clips, layout, guess: false });
  if (background) commands.push({ type: "SetGroupBackground", group, background });
  return { commands, group };
}

/** Toutes les clés de texte des recettes (`name`, `price`…) : un exemple traduit chacune. */
export function groupSampleKeys(): string[] {
  return [...new Set(RECIPES.flatMap((r) => r.lines.map((l) => l.text)))];
}
