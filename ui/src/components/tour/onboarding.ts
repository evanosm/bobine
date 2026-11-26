import { commands } from "../../bindings";
import { warnConfigNotSaved } from "../../lib/ipc";
import { createStore } from "../../lib/store";

/**
 * Ce que l'utilisateur a déjà vu de la découverte (V9) : parcours terminé ou passé, astuces
 * contextuelles montrées. Fichier `onboarding.json` du dossier de config (jamais dans le projet),
 * relu au lancement. Un fichier illisible vaut « rien vu » : au pire une astuce revient une fois.
 */
export type Onboarding = {
  /** Découverte terminée ou passée : on ne la propose plus à l'accueil. */
  tourSeen: boolean;
  /** Ids des astuces déjà montrées (une seule fois chacune). */
  tips: string[];
};

export const EMPTY_ONBOARDING: Onboarding = { tourSeen: false, tips: [] };

export const onboardingStore = createStore<Onboarding>(EMPTY_ONBOARDING);

/** Tolère un fichier ancien ou abîmé (testé). */
export function parseOnboarding(raw: string | null): Onboarding {
  if (!raw) return EMPTY_ONBOARDING;
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return EMPTY_ONBOARDING;
    const record = value as Record<string, unknown>;
    const tips = Array.isArray(record.tips)
      ? record.tips.filter((t): t is string => typeof t === "string")
      : [];
    return { tourSeen: record.tourSeen === true, tips };
  } catch {
    return EMPTY_ONBOARDING;
  }
}

export async function loadOnboarding(): Promise<void> {
  const raw = await commands.readUiConfig("onboarding").catch(() => null);
  onboardingStore.set(parseOnboarding(raw));
}

function save(next: Onboarding): void {
  onboardingStore.set(next);
  void commands.writeUiConfig("onboarding", JSON.stringify(next)).catch(warnConfigNotSaved);
}

export function markTourSeen(): void {
  if (!onboardingStore.get().tourSeen) save({ ...onboardingStore.get(), tourSeen: true });
}

export function markTipSeen(id: string): void {
  const current = onboardingStore.get();
  if (!current.tips.includes(id)) save({ ...current, tips: [...current.tips, id] });
}
