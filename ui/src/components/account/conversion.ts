import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { creditsLeftOf, creditsStage } from "./credits";

/**
 * Messages de conversion (V8) : solde de crédits bas ou à zéro. Le récapitulatif du mois et le
 * conseil après une absence sont retirés (0.4.3), l'essai Pro aussi (2026-11-28). Fonctions pures :
 * l'état déjà montré est passé en entrée et ressort en sortie, `sync.ts` le garde et affiche les
 * messages.
 */

/** Ce que l'utilisateur a déjà vu ; chaque champ est absent tant que rien n'a été montré. */
export type Seen = {
  /** `period_start` pour lequel l'alerte de solde bas / à zéro a été montrée. */
  creditsLow?: string;
  creditsZero?: string;
};

export type ConversionNotice = { kind: "creditsLow"; left: number } | { kind: "creditsZero" };

/**
 * Messages à montrer maintenant pour ces compteurs, et ce qu'il faut retenir. Chaque message est
 * montré une seule fois par période.
 */
export function conversionNotices(
  usage: Usage,
  seen: Seen,
): { notices: ConversionNotice[]; seen: Seen } {
  const notices: ConversionNotice[] = [];
  const next: Seen = { ...seen };
  const period = usage.period_start ?? "none";

  const stage = creditsStage(usage);
  if (stage === "creditsZero" && seen.creditsZero !== period) {
    notices.push({ kind: "creditsZero" });
    next.creditsZero = period;
  } else if (stage === "creditsLow" && seen.creditsLow !== period) {
    notices.push({ kind: "creditsLow", left: creditsLeftOf(usage) ?? 0 });
    next.creditsLow = period;
  }
  return { notices, seen: next };
}

const STORAGE_KEY = "bobine.conversion";

export function loadSeen(): Seen {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    return typeof parsed === "object" && parsed !== null ? (parsed as Seen) : {};
  } catch {
    return {};
  }
}

export function saveSeen(seen: Seen): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(seen));
  } catch {
    // Stockage indisponible : le message pourra revenir, sans gravité.
  }
}
