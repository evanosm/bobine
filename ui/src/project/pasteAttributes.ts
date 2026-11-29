import type { Clip, Command_Deserialize, Sequence } from "../bindings";
import type { ClipboardGroup } from "../state/selection";
import { takesMasks } from "./masks";

/**
 * « Coller les attributs » (0.6.4, UX-3, comme le Alt+V de Resolve) : on copie un clip, on
 * choisit ce qu'on recopie sur les clips sélectionnés, une étape d'annulation. Effets,
 * transformation et masques passent par `PasteAttributes` (Rust) ; la vitesse par les commandes
 * de vitesse existantes, placées AVANT (elles changent la durée, que `PasteAttributes` lit pour
 * couper les keyframes d'une cible plus courte).
 */

export type AttributePart = "effects" | "transform" | "speed" | "masks";
export const ATTRIBUTE_PARTS: readonly AttributePart[] = ["effects", "transform", "speed", "masks"];
export type AttributeChoice = Record<AttributePart, boolean>;

/** Le clip copié qui sert de source : le premier clip vidéo du presse-papiers encore là. */
export function attributeSource(clipboard: ClipboardGroup[], seq: Sequence): Clip | null {
  for (const group of clipboard) {
    for (const pasted of group) {
      if (pasted.kind !== "video") continue;
      const live = seq.tracks.flatMap((t) => t.clips).find((c) => c.id === pasted.clip.id);
      if (live) return live;
    }
  }
  return null;
}

/**
 * Ce que la source peut donner. Effets et masques seulement s'il y en a (coller une pile vide
 * viderait la cible sans le dire) ; la vitesse seulement d'un média qui n'est pas figé.
 */
export function availableParts(source: Clip): AttributeChoice {
  const speed = source.props.speed?.type ?? "constant";
  return {
    effects: (source.props.effects ?? []).length > 0,
    transform: true,
    speed: source.source.type === "media" && speed !== "freeze",
    masks: (source.props.masks ?? []).length > 0,
  };
}

/** Clips qui reçoivent : la sélection des pistes vidéo, sans la source. */
export function attributeTargets(seq: Sequence, selected: string[], source: Clip): Clip[] {
  return seq.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => selected.includes(c.id) && c.id !== source.id);
}

/** La transaction, ou `null` si rien ne s'applique (aucune part cochée ou aucune cible apte). */
export function pasteAttributesCommands(
  source: Clip,
  targets: Clip[],
  choice: AttributeChoice,
): Command_Deserialize[] | null {
  const can = availableParts(source);
  const want = (part: AttributePart) => choice[part] && can[part];
  const commands: Command_Deserialize[] = [];

  const media = targets.filter((c) => c.source.type === "media").map((c) => c.id);
  if (want("speed") && media.length > 0) {
    const speed = source.props.speed ?? { type: "constant" as const, rate: 1 };
    if (speed.type === "curve") {
      commands.push({
        type: "SetSpeedCurve",
        clips: media,
        preset: null,
        keyframes: speed.keyframes,
        sound: source.props.speed_sound ?? "follow",
        ripple: true,
      });
    } else if (speed.type === "constant") {
      commands.push({ type: "SetClipSpeed", clips: media, rate: speed.rate ?? 1, ripple: true });
      commands.push({
        type: "SetSpeedSound",
        clips: media,
        sound: source.props.speed_sound ?? "follow",
      });
    }
    commands.push({ type: "ReverseClip", clips: media, reversed: !!source.props.reversed });
    commands.push({ type: "SetRetime", clips: media, mode: source.props.retime ?? "repeat" });
  }

  // Mêmes refus que Rust : pas d'effet sur un nul ni une caméra, de masque sur une source qui
  // n'en prend pas. Une cible inapte à une part est laissée de côté pour toutes les parts
  // (la commande est une seule, pour tous les clips).
  const effects = want("effects");
  const transform = want("transform");
  const masks = want("masks");
  if (effects || transform || masks) {
    const able = targets.filter(
      (c) => (!effects || (!isNull(c) && c.source.type !== "camera")) && (!masks || takesMasks(c)),
    );
    if (able.length > 0) {
      commands.push({
        type: "PasteAttributes",
        source: source.id,
        clips: able.map((c) => c.id),
        effects,
        transform,
        masks,
      });
    }
  }
  return commands.length > 0 ? commands : null;
}

function isNull(clip: Clip): boolean {
  return clip.source.type === "null";
}
