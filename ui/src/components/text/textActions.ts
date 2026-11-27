import { open } from "@tauri-apps/plugin-dialog";
import type { Vec2 } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { addGraphicCommands, type GraphicContent } from "../../project/graphics";
import { type GroupPreset, groupPresetCommands } from "../../project/groupPresets";
import { playheadStore } from "../../project/playhead";
import {
  addShapeCommands,
  defaultShape,
  type EvaluatedPath,
  pathShape,
  type ShapeKind,
} from "../../project/shapes";
import { presetAnimators, setAnimators, type TitlePreset } from "../../project/textAnimators";
import { type TitleTemplate, templateStyle } from "../../project/textPresets";
import { activeSequence, projectStore } from "../../project/useProject";
import type { GraphicItem } from "../../state/graphicDrag";
import { selectClips } from "../../state/selection";
import { centeredPath } from "../viewer/pen";

/**
 * Ajouter un texte (V3) à la tête de lecture, puis le sélectionner
 * (l'Inspector s'ouvre sur l'onglet Texte). Utilisé par le panneau Texte, la palette et le menu.
 */
export type DropPlace = {
  seconds: number;
  /** Décalage du centre en pixels de séquence (dépôt dans le viewer). */
  position?: Vec2;
  track?: string;
};

async function addGraphic(
  content: GraphicContent,
  labelKey: string,
  place?: DropPlace,
  animation?: TitlePreset,
): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const placed = place?.position ? { ...content, position: place.position } : content;
  const result = addGraphicCommands(
    project,
    place?.seconds ?? playheadStore.get().seconds,
    placed,
    place?.track,
  );
  if (!result) return;
  // Titre animé de la bibliothèque (US-8.3) : posé ET animé en une seule étape d'annulation.
  const commands = animation
    ? [
        ...result.commands,
        setAnimators(
          result.clip,
          presetAnimators(
            animation,
            content.style?.font_size ?? 96,
            project.settings.still_image_duration,
          ),
        ),
      ]
    : result.commands;
  if (await run(labelKey, commands)) selectClips([result.clip]);
}

/** Pose un texte (un modèle de titre, et un titre animé s'il est donné) à la tête de lecture. */
export function addText(
  template?: TitleTemplate,
  place?: DropPlace,
  animation?: TitlePreset,
): void {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const preset = template ? templateStyle(template, sequence) : null;
  void addGraphic(
    {
      kind: "text",
      text: tk(`text.templates.${template ?? "plain"}Sample`),
      ...(preset ? { style: preset.style, position: preset.position } : {}),
    },
    "history.addText",
    place,
    animation,
  );
}

export const FONT_EXTENSIONS = ["ttf", "otf"];

/** Rend des polices (TTF, OTF) utilisables par les textes du projet : une étape d'annulation. */
export async function importFonts(paths?: string[]): Promise<void> {
  let files = paths;
  if (!files) {
    const picked = await open({
      multiple: true,
      directory: false,
      filters: [{ name: i18n.t("text.fonts.files"), extensions: FONT_EXTENSIONS }],
    });
    if (!picked) return;
    files = Array.isArray(picked) ? picked : [picked];
  }
  if (files.length === 0) return;
  await run("history.importFonts", [{ type: "ImportFonts", paths: files }], {
    count: files.length,
  });
}

/** Pose une forme de base (0.6) à la tête de lecture (ou où on l'a lâchée), puis la sélectionne. */
export async function addShape(kind: ShapeKind, place?: DropPlace): Promise<void> {
  const project = projectStore.get().project;
  const sequence = activeSequence(project);
  if (!project || !sequence) return;
  const result = addShapeCommands(
    project,
    place?.seconds ?? playheadStore.get().seconds,
    defaultShape(kind, sequence),
    place?.position,
    place?.track,
  );
  if (result && (await run("history.addShape", result.commands))) selectClips([result.clip]);
}

/**
 * Forme libre dessinée à la plume (0.6), en pixels de séquence depuis le centre du cadre : posée à
 * la tête de lecture, centrée sur ses points, en UNE transaction, puis sélectionnée.
 */
export async function addPathShape(drawn: EvaluatedPath): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const { center, path } = centeredPath(drawn);
  const result = addShapeCommands(project, playheadStore.get().seconds, pathShape(path), center);
  if (result && (await run("history.drawPath", result.commands))) selectClips([result.clip]);
}

/** Pose ce que le panneau Texte a fait glisser (le même chemin que le clic). */
export function placeGraphic(item: GraphicItem, place?: DropPlace): void {
  if (item.type === "shape") void addShape(item.kind, place);
  else addText(item.template, place, item.animation);
}

/** Préréglage de groupe (0.6-G) à la tête de lecture : textes rangés, groupe sélectionné. */
export async function addGroupPreset(preset: GroupPreset): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const texts: Record<string, string> = {};
  for (const key of ["button", "tag", "bullet1", "bullet2", "bullet3", "name", "role"]) {
    texts[key] = tk(`group.samples.${key}`);
  }
  const made = groupPresetCommands(project, preset, playheadStore.get().seconds, texts);
  if (!made) return;
  const name = tk(`group.presets.${preset}`);
  if (await run("history.addGroupPreset", made.commands, { name })) selectClips([made.group]);
}
