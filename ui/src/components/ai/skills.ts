import { commands, type ExtensionView } from "../../bindings";
import { extensionsStore, localizedName } from "../../extensions/extensions";
import { reportIpcError } from "../../lib/ipc";
import { aiSettingsStore } from "./agent";

/**
 * Skills choisis dans la conversation de Bob (2026-11-26, demande de l'utilisateur) : un skill
 * installé et activé ne part chez Bob que s'il est coché ici. Le choix est gardé côté Rust
 * (`AiSettings.skills`), envoyé à chaque demande, et Rust refiltre (installé, activé, compatible).
 */
export type SkillOption = { id: string; name: string };

/** Comme `MAX_ACTIVE_SKILLS` côté Rust. */
export const MAX_SKILLS = 5;

/** Les skills qu'on peut cocher : installés, activés, que cette version de Bobine sait charger. */
export function availableSkills(list: ExtensionView[]): SkillOption[] {
  return list
    .filter((e) => e.extension.kind === "skill" && e.extension.enabled && e.supported)
    .map((e) => ({ id: e.extension.id, name: localizedName(e.extension.name) || e.extension.id }));
}

/**
 * Le choix qui compte vraiment : les ids enregistrés encore disponibles (un skill désinstallé ou
 * désactivé en sort sans erreur), dans l'ordre de la liste, 5 au plus.
 */
export function effectiveSkills(chosen: string[], available: SkillOption[]): SkillOption[] {
  return available.filter((s) => chosen.includes(s.id)).slice(0, MAX_SKILLS);
}

/** Coche ou décoche un skill ; au-delà de 5, rien ne change. Renvoie les ids à enregistrer. */
export function toggleSkill(chosen: string[], available: SkillOption[], id: string): string[] {
  const current = effectiveSkills(chosen, available).map((s) => s.id);
  if (current.includes(id)) return current.filter((x) => x !== id);
  if (current.length >= MAX_SKILLS || !available.some((s) => s.id === id)) return current;
  return [...current, id];
}

/** Ce que montre le bouton : aucun style, le nom du seul style, ou leur nombre. */
export function skillsSummary(
  chosen: SkillOption[],
): { kind: "none" } | { kind: "one"; name: string } | { kind: "many"; count: number } {
  const [first] = chosen;
  if (!first) return { kind: "none" };
  if (chosen.length === 1) return { kind: "one", name: first.name };
  return { kind: "many", count: chosen.length };
}

/** Skills cochés en ce moment (fenêtre principale). */
export function currentSkills(): SkillOption[] {
  return effectiveSkills(
    aiSettingsStore.get()?.skills ?? [],
    availableSkills(extensionsStore.get()),
  );
}

/** Coche ou décoche, puis enregistre dans les réglages de Bob (affiché tout de suite). */
export async function toggleChosenSkill(id: string): Promise<void> {
  try {
    const settings = aiSettingsStore.get() ?? (await commands.getAiSettings());
    const skills = toggleSkill(settings.skills ?? [], availableSkills(extensionsStore.get()), id);
    const next = { ...settings, skills };
    aiSettingsStore.set(next);
    aiSettingsStore.set(await commands.saveAiSettings(next));
  } catch (error) {
    reportIpcError(error);
  }
}
