import { open } from "@tauri-apps/plugin-dialog";
import type { Command_Deserialize, Project, Vec2 } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { addGraphicCommands, type GraphicContent } from "../../project/graphics";
import { type GroupPreset, groupPresetCommands } from "../../project/groupPresets";
import { type Drawn, drawnShapeSource } from "../../project/maskTools";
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

/**
 * Commandes d'un texte (modèle de titre, et titre animé s'il est donné) posé à `seconds` : le
 * même chemin pour le clic, le dépôt et les vignettes du tiroir Texte (rendues par le moteur).
 */
export function textCommands(
  project: Project,
  seconds: number,
  template?: TitleTemplate,
  animation?: TitlePreset,
  place?: Omit<DropPlace, "seconds">,
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const preset = template ? templateStyle(template, sequence) : null;
  const content: GraphicContent = {
    kind: "text",
    text: tk(`text.templates.${template ?? "plain"}Sample`),
    ...(preset ? { style: preset.style, position: preset.position } : {}),
    ...(place?.position ? { position: place.position } : {}),
  };
  const result = addGraphicCommands(project, seconds, content, place?.track);
  if (!result || !animation) return result;
  // Titre animé de la bibliothèque (US-8.3) : posé ET animé en une seule étape d'annulation.
  const animators = presetAnimators(
    animation,
    content.style?.font_size ?? 96,
    project.settings.still_image_duration,
  );
  return {
    clip: result.clip,
    commands: [...result.commands, setAnimators(result.clip, animators)],
  };
}

/** Pose un texte (un modèle de titre, et un titre animé s'il est donné) à la tête de lecture. */
export function addText(
  template?: TitleTemplate,
  place?: DropPlace,
  animation?: TitlePreset,
): void {
  const project = projectStore.get().project;
  if (!project) return;
  const seconds = place?.seconds ?? playheadStore.get().seconds;
  const result = textCommands(project, seconds, template, animation, place);
  if (!result) return;
  void run("history.addText", result.commands).then((ok) => {
    if (ok) selectClips([result.clip]);
  });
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

/**
 * Forme tirée dans le viewer avec un outil de la barre (sans calque à masquer, comme After
 * Effects qui crée alors un calque de forme) : posée à la tête de lecture, en UNE transaction.
 */
export async function addDrawnShape(drawn: Drawn): Promise<void> {
  const project = projectStore.get().project;
  const sequence = activeSequence(project);
  if (!project || !sequence) return;
  const { shape, position } = drawnShapeSource(drawn, sequence);
  const result = addShapeCommands(project, playheadStore.get().seconds, shape, position);
  if (result && (await run("history.addShape", result.commands))) selectClips([result.clip]);
}

/** Pose ce que le panneau Texte a fait glisser (le même chemin que le clic). */
export function placeGraphic(item: GraphicItem, place?: DropPlace): void {
  if (item.type === "shape") void addShape(item.kind, place);
  else addText(item.template, place, item.animation);
}

/** Textes d'exemple des préréglages de groupe, dans la langue de l'interface. */
export function groupSampleTexts(): Record<string, string> {
  const texts: Record<string, string> = {};
  for (const key of ["button", "tag", "bullet1", "bullet2", "bullet3", "name", "role"]) {
    texts[key] = tk(`group.samples.${key}`);
  }
  return texts;
}

/** Préréglage de groupe (0.6-G) à la tête de lecture : textes rangés, groupe sélectionné. */
export async function addGroupPreset(preset: GroupPreset): Promise<void> {
  const project = projectStore.get().project;
  if (!project) return;
  const made = groupPresetCommands(
    project,
    preset,
    playheadStore.get().seconds,
    groupSampleTexts(),
  );
  if (!made) return;
  const name = tk(`group.presets.${preset}`);
  if (await run("history.addGroupPreset", made.commands, { name })) selectClips([made.group]);
}
