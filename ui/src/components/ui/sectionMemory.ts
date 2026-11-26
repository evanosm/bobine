import { pref } from "../../settings/prefs";

/**
 * Niveau d'un réglage (refonte UI, « Essentiel, Avancé, Expert ») : l'Essentiel est ouvert,
 * le reste replié. Le choix de l'utilisateur est mémorisé par id de section.
 */
export type SectionLevel = "essential" | "advanced" | "expert";

const PREFIX = "bobine.section.";

const RANK: Record<SectionLevel, number> = { essential: 0, advanced: 1, expert: 2 };

/** Ouverte d'office si son niveau ne dépasse pas le « Détail de l'interface » choisi (Réglages). */
export function defaultOpen(level: SectionLevel): boolean {
  return RANK[level] <= RANK[pref<SectionLevel>("general.detail")];
}

/** Ouverte ou repliée : le dernier choix pour cet id, sinon le défaut de son niveau. */
export function readSectionOpen(id: string, level: SectionLevel): boolean {
  try {
    const saved = localStorage.getItem(PREFIX + id);
    if (saved === "open") return true;
    if (saved === "closed") return false;
  } catch {
    // Stockage indisponible (fenêtre privée, tests) : le défaut du niveau.
  }
  return defaultOpen(level);
}

export function writeSectionOpen(id: string, open: boolean): void {
  try {
    localStorage.setItem(PREFIX + id, open ? "open" : "closed");
  } catch {
    // Mémoire de confort seulement : sans stockage, la section suit son niveau.
  }
}
