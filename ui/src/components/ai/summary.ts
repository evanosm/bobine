import type { Command_Deserialize } from "../../bindings";
import { tk } from "../../i18n";

/** Familles d'un résumé : ce que l'utilisateur comprend, jamais un nom de commande. */
type Group =
  | "added"
  | "removed"
  | "cuts"
  | "moved"
  | "texts"
  | "effects"
  | "animations"
  | "sound"
  | "structure"
  | "adjusted";

/** Ordre d'affichage : ce qui change le plus le montage d'abord. */
const ORDER: Group[] = [
  "added",
  "removed",
  "cuts",
  "moved",
  "texts",
  "effects",
  "animations",
  "sound",
  "structure",
  "adjusted",
];

const ADDED = new Set([
  "AddClip",
  "DuplicateClip",
  "AddTextClip",
  "AddShape",
  "AddNull",
  "AddCamera",
  "AddAdjustmentLayer",
  "PasteClips",
  "FreezeFrame",
  "ReplaceClipMedia",
]);
const MOVED = new Set([
  "MoveClip",
  "TrimClip",
  "RollEdit",
  "SlipClip",
  "SlideClip",
  "SetClipSpeed",
  "StretchClip",
]);
const TEXTS = new Set(["SetTextContent", "SetTextStyle", "SetTextAnimators", "SetTextPath"]);
const EFFECTS = new Set([
  "AddEffect",
  "SetEffect",
  "RemoveEffect",
  "MoveEffect",
  "DuplicateEffect",
  "ApplyEffectPreset",
  "PunchIn",
  "AddTrackEffect",
  "SetTrackEffect",
  "MoveTrackEffect",
  "RemoveTrackEffect",
  "AddMask",
  "SetMask",
  "SetMaskPath",
  "SetMaskParent",
  "PasteAttributes",
  "SetRetime",
  "RemoveMask",
  "AddTransition",
  "RemoveTransition",
  "SetTransitionParams",
]);
const SOUND = new Set(["SetCleanVoice", "SetSpeedSound"]);
const STRUCTURE = new Set([
  "AddTrack",
  "RemoveTrack",
  "SetTrackState",
  "SetSequenceSettings",
  "CreateSequence",
  "DuplicateSequence",
  "RenameSequence",
  "SetActiveSequence",
  "DeleteSequence",
  "AddMarker",
  "RemoveMarker",
  "UpdateMarker",
  "LinkClips",
  "UnlinkClips",
  "AddGroup",
  "Ungroup",
  "SetParent",
  "ClearParent",
  "SetAutoLayout",
  "SetGroupBackground",
  "SetLayoutItem",
  "ReorderLayoutItem",
  "SetCameraLink",
]);

/** Famille d'une commande et poids (une suppression de 3 clips compte pour 3). */
function classify(c: Command_Deserialize): { group: Group; weight: number } {
  switch (c.type) {
    case "DeleteClips":
      return { group: "removed", weight: Math.max(1, c.clips.length) };
    case "RippleDeleteRange":
    case "LiftRange":
      return { group: "cuts", weight: 1 };
    case "SplitClip":
      return { group: "cuts", weight: 1 };
    case "SetClipProp":
      return { group: c.prop === "volume_db" ? "sound" : "adjusted", weight: 1 };
    case "SetCompositionValues":
      return { group: "adjusted", weight: 1 };
    case "SetBlendMode":
    case "SetClipFade":
      return { group: "effects", weight: 1 };
    case "SetKeyframe":
    case "RemoveKeyframe":
    case "SetKeyframeEasing":
    case "SetKeyframeTangents":
    case "MoveKeyframes":
    case "ScaleKeyframes":
    case "PasteKeyframes":
    case "ReverseKeyframes":
    case "StaggerKeyframes":
    case "ClearAnimation":
    case "AddBehavior":
    case "SetBehavior":
    case "RemoveBehavior":
    case "SetSpeedCurve":
    case "PinSpeedFrame":
    case "UnpinSpeedFrame":
      return { group: "animations", weight: 1 };
    default:
      break;
  }
  if (ADDED.has(c.type)) return { group: "added", weight: 1 };
  if (MOVED.has(c.type)) return { group: "moved", weight: 1 };
  if (TEXTS.has(c.type)) return { group: "texts", weight: 1 };
  if (EFFECTS.has(c.type)) return { group: "effects", weight: 1 };
  if (SOUND.has(c.type)) return { group: "sound", weight: 1 };
  if (STRUCTURE.has(c.type)) return { group: "structure", weight: 1 };
  return { group: "adjusted", weight: 1 };
}

/**
 * Le bilan d'une transaction en groupes lisibles, un par famille et dans l'ordre fixe
 * d'`ORDER` : « 3 éléments ajoutés », « 2 clips supprimés ». Pur, testé (`summary.test.ts`).
 */
export function summarizeGroups(commands: Command_Deserialize[]): string[] {
  const counts = new Map<Group, number>();
  for (const c of commands) {
    const { group, weight } = classify(c);
    counts.set(group, (counts.get(group) ?? 0) + weight);
  }
  return ORDER.flatMap((group) => {
    const count = counts.get(group);
    return count ? [tk(`agentSummary.groups.${group}`, { count })] : [];
  });
}

/** Le même bilan en une phrase courte : « 3 éléments ajoutés, 2 clips supprimés ». */
export function summarizeCommands(commands: Command_Deserialize[]): string {
  return summarizeGroups(commands).join(", ");
}
