import type { Clip } from "../../bindings";
import type { AppliedRow, PinKind } from "./appliedRows";
import type { Selected } from "./PropField";

/**
 * Structure de l'Inspector (Scène, 0.6.1) : la nature de la sélection, ses onglets, et où mener
 * une demande `focusInspectorSection` venue d'ailleurs (mini-barre, palette, Bob). Module pur
 * (testé) : aucun rendu ici.
 */
export type InspectorBlock = "style" | "frame" | "sound" | "animation";

const ORDER: InspectorBlock[] = ["style", "frame", "sound", "animation"];

/** Id d'un bloc (attribut `data-section`, mémoire du repli des `Section`, focus). */
export const sectionId = (
  block: InspectorBlock | "frame.more" | "sound.more" | "effects" | "voice",
) => `inspector.${block}`;

/** La sélection rangée par nature de clip. */
export type SelectionGroups = {
  /** Tout ce qui n'est pas sur une piste audio. */
  visuals: Selected[];
  /** Ce qui dessine une image (même liste que `visuals`). */
  videos: Selected[];
  texts: Clip[];
  shapes: Clip[];
  audios: Selected[];
  /** Un seul clip, ou une vidéo et son audio liés : réglages fins (keyframes, effets). */
  single: boolean;
};

export function groupSelection(selected: Selected[]): SelectionGroups {
  const visuals = selected.filter((s) => s.track.kind !== "audio");
  const audios = selected.filter((s) => s.track.kind === "audio");
  return {
    visuals,
    videos: visuals,
    texts: visuals.filter((s) => s.clip.source.type === "text").map((s) => s.clip),
    shapes: visuals.filter((s) => s.clip.source.type === "shape").map((s) => s.clip),
    audios,
    single:
      selected.length === 1 ||
      (selected.length === 2 && visuals.length === 1 && audios.length === 1),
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
    // Entrée, sortie, fondus : ce qui a une image, sauf une caméra (mouvements dans son cadre).
    animation: g.visuals.some((s) => s.clip.source.type !== "camera"),
  };
  return ORDER.filter((block) => shown[block]);
}

/** Nature d'une sélection : choisit l'en-tête et les onglets. */
export type InspectorKind =
  | "video"
  | "image"
  | "audio"
  | "text"
  | "shape"
  | "group"
  | "camera"
  | "adjustment"
  | "null"
  | "mixed";

/** Nature d'un média d'après le projet (`MediaInfo.kind`), `undefined` s'il est inconnu. */
export type MediaKindOf = (clip: Clip) => string | undefined;

function kindOfClip(selected: Selected, mediaKind: MediaKindOf): InspectorKind {
  if (selected.track.kind === "audio") return "audio";
  const source = selected.clip.source;
  if (source.type === "media") return mediaKind(selected.clip) === "image" ? "image" : "video";
  return source.type;
}

/**
 * Une seule nature (une vidéo et son son liés : la vidéo) ; plusieurs clips de même nature
 * gardent la leur, sinon `mixed`.
 */
export function kindOf(selected: Selected[], mediaKind: MediaKindOf): InspectorKind {
  const g = groupSelection(selected);
  const main = g.single ? (g.visuals[0] ?? selected[0]) : undefined;
  if (main) return kindOfClip(main, mediaKind);
  const kinds = new Set(selected.map((s) => kindOfClip(s, mediaKind)));
  const [only] = [...kinds];
  return kinds.size === 1 && only ? only : "mixed";
}

/** Onglets de l'Inspector. Le premier porte ce qui fait la nature du clip. */
export type InspectorTab = "text" | "shape" | "group" | "frame" | "effects" | "animation" | "sound";

/**
 * Les onglets d'une sélection, dans l'ordre. Texte, forme et groupe gardent effets et masques
 * dans Cadre (trois onglets) ; un média et un calque d'effets ont l'onglet Effets. Les effets ne
 * se règlent que sur un clip à la fois : plusieurs images n'ont que Cadre et Animation.
 */
export function tabsFor(kind: InspectorKind, groups: SelectionGroups): InspectorTab[] {
  const sound: InspectorTab[] = groups.audios.length > 0 ? ["sound"] : [];
  const single = groups.visuals.length === 1;
  switch (kind) {
    case "text":
      return ["text", "frame", "animation"];
    case "shape":
      return single ? ["shape", "frame", "animation"] : ["frame", "animation"];
    case "group":
      return single ? ["group", "frame", "animation"] : ["frame", "animation"];
    case "video":
    case "image":
      return single
        ? ["frame", "effects", "animation", ...sound]
        : ["frame", "animation", ...sound];
    case "audio":
      return ["sound", "effects"];
    case "camera":
    case "null":
      return ["frame", "animation"];
    case "adjustment":
      return single ? ["effects", "animation"] : ["frame", "animation"];
    case "mixed":
      return groups.visuals.length > 0 ? ["frame", "animation", ...sound] : ["sound", "effects"];
  }
}

/** Où mener une demande : un bloc, ou une ligne (déjà là, ou à faire apparaître). */
export type FocusTarget =
  | { type: "section"; id: string }
  | { type: "row"; id: string }
  | { type: "pin"; kind: PinKind };

export type FocusContext = {
  blocks: InspectorBlock[];
  rows: AppliedRow[];
  /** Lignes qu'on peut faire apparaître pour cette sélection. */
  pinnable: PinKind[];
};

/**
 * Noms courants d'une demande (anciens onglets et sections, mini-barre, Bob) vers ce qui porte
 * le réglage. `null` : la sélection n'a rien de tel.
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
    case "add":
      return (
        row((r) => r.kind === "entry" || r.kind === "motion" || r.kind === "exit") ??
        section("animation") ??
        section("sound")
      );
    case "fade":
    case "fades":
      return row((r) => r.kind === "fade") ?? pin("fade");
    case "speed":
      return row((r) => r.kind === "speed") ?? pin("speed");
    case "effects":
    case "effect":
      if (blocks.includes("frame")) return { type: "section", id: sectionId("effects") };
      // Un son : ses effets, c'est le nettoyage de la voix.
      return blocks.includes("sound") ? { type: "section", id: sectionId("voice") } : null;
    default:
      return null;
  }
}

/** Onglets possibles d'une section, par préférence (le premier présent l'emporte). */
const SECTION_TABS: [test: (id: string) => boolean, tabs: InspectorTab[]][] = [
  [(id) => id === sectionId("style"), ["text", "shape", "group", "frame"]],
  [(id) => id.startsWith("inspector.text"), ["text"]],
  [(id) => id === "inspector.group", ["group", "frame"]],
  [(id) => id === sectionId("effects") || id === "inspector.masks", ["effects", "frame"]],
  [(id) => id === sectionId("voice"), ["effects", "sound"]],
  [(id) => id.startsWith(sectionId("sound")), ["sound"]],
  [(id) => id === sectionId("animation") || id === "inspector.behaviors", ["animation"]],
  [(id) => id.startsWith(sectionId("frame")), ["frame", "effects"]],
];

/**
 * L'onglet qui porte ce que vise une demande, parmi ceux de la sélection. Une ligne (entrée,
 * fondu, vitesse, keyframes) est dans Animation, ou dans Son pour un son.
 */
export function tabOf(target: FocusTarget, tabs: InspectorTab[]): InspectorTab | null {
  const wanted: InspectorTab[] =
    target.type === "section"
      ? (SECTION_TABS.find(([test]) => test(target.id))?.[1] ?? [])
      : ["animation", "sound"];
  return wanted.find((tab) => tabs.includes(tab)) ?? tabs[0] ?? null;
}
