import type { Clip } from "../../bindings";
import type { AppliedRow, PinKind } from "./appliedRows";
import type { Selected } from "./PropField";

/**
 * Structure de l'Inspector (prototype Propriétés) : quelques blocs toujours là (le style d'un
 * texte, le cadre, le son), puis la pile « Appliqué ». Ce module est pur (testé) : quels blocs
 * pour une sélection, et où mener une demande `focusInspectorSection` venue d'ailleurs (barre
 * contextuelle, Bob).
 */
export type InspectorBlock = "style" | "frame" | "sound";

const ORDER: InspectorBlock[] = ["style", "frame", "sound"];

/** Id d'un bloc (attribut `data-section`, mémoire du repli des `Section`, focus). */
export const sectionId = (block: InspectorBlock | "frame.more" | "sound.more" | "effects") =>
  `inspector.${block}`;

/** La sélection rangée par nature de clip. */
export type SelectionGroups = {
  /** Tout ce qui n'est pas sur une piste audio. */
  visuals: Selected[];
  /** Ce qui dessine une image : média ou texte. */
  videos: Selected[];
  texts: Clip[];
  /** Formes (0.6) : leur bloc Style montre la géométrie, le remplissage, le contour. */
  shapes: Clip[];
  audios: Selected[];
  /** Un seul clip, ou une vidéo et son audio liés : réglages fins (keyframes, effets). */
  single: boolean;
};

export function groupSelection(selected: Selected[]): SelectionGroups {
  const visuals = selected.filter((s) => s.track.kind !== "audio");
  const videos = visuals;
  const audios = selected.filter((s) => s.track.kind === "audio");
  return {
    visuals,
    videos,
    texts: videos.filter((s) => s.clip.source.type === "text").map((s) => s.clip),
    shapes: videos.filter((s) => s.clip.source.type === "shape").map((s) => s.clip),
    audios,
    single:
      selected.length === 1 ||
      (selected.length === 2 && videos.length === 1 && audios.length === 1),
  };
}

/** Les blocs fixes qui ont un sens pour la sélection, dans l'ordre d'affichage. */
export function blocksFor(selected: Selected[]): InspectorBlock[] {
  if (selected.length === 0) return [];
  const g = groupSelection(selected);
  const shown: Record<InspectorBlock, boolean> = {
    style: g.texts.length > 0 || g.shapes.length === 1,
    frame: g.visuals.length > 0,
    sound: g.audios.length > 0,
  };
  return ORDER.filter((block) => shown[block]);
}

/** Où mener une demande : un bloc, une ligne de la pile, une ligne à faire apparaître, ou Ajouter. */
export type FocusTarget =
  | { type: "section"; id: string }
  | { type: "row"; id: string }
  | { type: "pin"; kind: PinKind }
  | { type: "add" };

export type FocusContext = {
  blocks: InspectorBlock[];
  rows: AppliedRow[];
  /** Lignes qu'on peut faire apparaître pour cette sélection. */
  pinnable: PinKind[];
};

/**
 * Noms courants d'une demande (anciens onglets et sections, barre contextuelle, Bob) vers ce
 * qui porte le réglage. `null` : la sélection n'a rien de tel.
 */
export function resolveFocus(requested: string, context: FocusContext): FocusTarget | null {
  const { blocks, rows, pinnable } = context;
  const name = requested.startsWith("inspector.")
    ? requested.slice("inspector.".length)
    : requested;
  const section = (block: InspectorBlock, id: string = sectionId(block)): FocusTarget | null =>
    blocks.includes(block) ? { type: "section", id } : null;
  const row = (test: (r: AppliedRow) => boolean): FocusTarget | null => {
    const found = rows.find(test);
    return found ? { type: "row", id: found.id } : null;
  };
  const pin = (kind: PinKind): FocusTarget | null =>
    pinnable.includes(kind) ? { type: "pin", kind } : null;
  const add = (): FocusTarget | null =>
    rows.length > 0 || blocks.length > 0 ? { type: "add" } : null;
  const more = () =>
    section("frame", sectionId("frame.more")) ?? section("sound", sectionId("sound.more"));

  switch (name) {
    case "style":
    case "text":
    case "shape":
      return section("style");
    case "frame":
    case "video":
    case "transform":
    case "position":
      return section("frame");
    case "crop":
    case "anchor":
    case "frame.more":
    case "frame.crop":
    case "frame.anchor":
    case "clip":
    case "sound.more":
      return more();
    case "sound":
    case "audio":
    case "balance":
      return section("sound");
    case "volume":
      return row((r) => r.kind === "motion" && r.prop === "volume_db") ?? section("sound");
    case "animation":
    case "keyframes":
    case "easing":
      return row((r) => r.kind === "entry" || r.kind === "motion" || r.kind === "exit") ?? add();
    case "fade":
    case "fades":
      return row((r) => r.kind === "fade") ?? pin("fade");
    case "speed":
      return row((r) => r.kind === "speed") ?? pin("speed");
    case "effects":
    case "effect":
      return blocks.includes("frame") ? { type: "section", id: sectionId("effects") } : null;
    case "add":
      return add();
    default:
      return null;
  }
}
