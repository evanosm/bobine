import type { Command_Deserialize } from "../../bindings";
import { tk } from "../../i18n";

/**
 * Ce que le curseur de l'agent (ou d'un client MCP) dit pendant qu'il travaille : une phrase
 * simple par famille d'outils (« déplace un clip », « règle la composition »), jamais un
 * identifiant ni le détail technique de la commande (qui reste dans la liste des commandes).
 */
const FAMILIES: [RegExp, string][] = [
  [/Keyframe|Animation/, "animate"],
  [/Speed|Reverse|Freeze/, "speed"],
  [/Transition|Fade/, "transitions"],
  [/Marker/, "markers"],
  [/Track/, "tracks"],
  [/Sequence/, "composition"],
  [/MediaRange/, "rushes"],
  [/^(AddClip|DuplicateClip)$/, "add"],
  [/^(MoveClip|SlideClip|RollEdit)$/, "move"],
  [/^(TrimClip|SlipClip)$/, "trim"],
  [/^SplitClip$/, "cut"],
  [/Delete|Lift/, "remove"],
  [/^(SetClipProp|SetCrop|SetPipStyle)$/, "frame"],
];

export function cursorPhrase(command: Pick<Command_Deserialize, "type">): string {
  const family = FAMILIES.find(([pattern]) => pattern.test(command.type))?.[1] ?? "edit";
  return tk(`agentCursor.steps.${family}`);
}

const UUID = /[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}/gi;
const KNOWN: Record<string, string> = {
  "claude ai": "Claude",
  "claude desktop": "Claude",
  "claude code": "Claude Code",
};

/**
 * Nom lisible d'un client MCP : sans identifiant (uuid, longue suite hexadécimale), tirets et
 * soulignés remplacés par des espaces, première lettre en capitale. « MCP » à défaut.
 */
export function clientLabel(raw: string | null | undefined): string {
  const cleaned = (raw ?? "")
    .replace(UUID, " ")
    .replace(/[-_.:/]+/g, " ")
    // Après les séparateurs : `_` compte comme une lettre pour `\b`.
    .replace(/\b[0-9a-f]{12,}\b/gi, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned) return "MCP";
  const known = KNOWN[cleaned.toLowerCase()];
  if (known) return known;
  return cleaned.charAt(0).toUpperCase() + cleaned.slice(1);
}
