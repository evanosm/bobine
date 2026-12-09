import {
  type Command_Deserialize,
  type CommandError,
  commands,
  type MediaError,
  type Origin,
} from "../bindings";
import i18n, { tk } from "../i18n";
import { notify } from "../lib/notifications";

/**
 * Envoie une transaction à `dispatch` : l'UNIQUE façon de modifier le projet (knowledge/02).
 * `labelKey` est traduit dans la langue courante : c'est le libellé de l'Historique.
 * En cas de refus, le projet ne change pas et l'erreur est affichée, traduite.
 * Renvoie `true` si la transaction est appliquée.
 */
export async function run(
  labelKey: string,
  list: Command_Deserialize[],
  labelValues?: Record<string, string | number>,
  origin: Origin = "user",
  /** `labelKey` est déjà un texte traduit (proposition de l'IA). */
  literalLabel = false,
): Promise<boolean> {
  if (list.length === 0) return false;
  try {
    await commands.dispatch({
      label: literalLabel ? labelKey : tk(labelKey, labelValues),
      origin,
      commands: list,
    });
    return true;
  } catch (error) {
    notify("error", translateCommandError(error));
    return false;
  }
}

function hasCode(value: unknown): value is { code: string } {
  return typeof value === "object" && value !== null && "code" in value;
}

/** L'UI traduit une erreur à partir de son `code` stable (knowledge/01, Traductions). */
export function translateCommandError(error: unknown): string {
  if (!hasCode(error)) return i18n.t("errors.unknown");
  const e = error as CommandError;
  const key = `errors.command.${e.code}`;
  return i18n.exists(key) ? tk(key) : i18n.t("errors.unknown");
}

export function translateMediaError(error: unknown): string {
  if (!hasCode(error)) return i18n.t("errors.unknown");
  const e = error as MediaError;
  if (e.code === "unsupported_codec") {
    return i18n.t("errors.media.unsupported_codec", { codec: e.codec });
  }
  // SVG refusé (0.6-D) : une phrase qui dit pourquoi et quoi faire.
  if (e.code === "svg_refused") return tk(`errors.media.svg_refused.${e.reason}`);
  if (e.code === "composition_refused") {
    return tk(`errors.media.composition_refused.${e.reason}`);
  }
  return tk(`errors.media.${e.code}`);
}

export async function undo(): Promise<void> {
  try {
    await commands.undo();
  } catch {
    // rien à annuler : pas une erreur à afficher
  }
}

export async function redo(): Promise<void> {
  try {
    await commands.redo();
  } catch {
    // rien à refaire
  }
}
