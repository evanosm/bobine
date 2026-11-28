import type { Plan, MonthlyUsage_Serialize as Usage } from "../../bindings";
import i18n from "../../i18n";

/**
 * Crédits de Bob (docs/compte/credits.md) : 1 crédit = 1 centime de dollar de coût réel, décompté
 * par le serveur, seul juge du solde. Ici, uniquement des fonctions pures : solde, seuils
 * d'alerte, pack modulable, recalage de l'estimation d'une demande.
 */

/** Solde du mois (packs non compris), ou `null` avec un serveur d'avant les crédits. */
export function monthCredits(usage: Usage): { used: number; limit: number; left: number } | null {
  const credits = usage.credits;
  return credits ? { used: credits.used, limit: credits.limit, left: credits.left } : null;
}

/** Crédits restants dans les packs achetés ou offerts (sans expiration). */
export function packCreditsLeft(usage: Usage): number {
  return usage.packs.reduce((sum, pack) => sum + (pack.credits_left ?? 0), 0);
}

/** Solde total : le reste du mois plus les packs ; `null` si le serveur ne compte pas encore en crédits. */
export function creditsLeftOf(usage: Usage): number | null {
  const month = monthCredits(usage);
  if (!month) return null;
  return Math.max(0, month.left) + packCreditsLeft(usage);
}

/** Part du mois restante sous laquelle on prévient, une fois par période. */
export const LOW_SHARE = 0.2;

/**
 * Alerte due : « solde bas » quand il reste 20 % du mois ou moins et aucun pack, « à zéro » quand
 * mois et packs sont vides. Rien tant que le serveur ne parle pas en crédits.
 */
export function creditsStage(usage: Usage): "creditsLow" | "creditsZero" | null {
  const month = monthCredits(usage);
  const left = creditsLeftOf(usage);
  if (!month || left === null || month.limit <= 0) return null;
  if (left <= 0) return "creditsZero";
  if (packCreditsLeft(usage) === 0 && month.left <= month.limit * LOW_SHARE) return "creditsLow";
  return null;
}

/** Crédits offerts par le parrainage, au parrain et au filleul, au premier paiement du filleul. */
export const REFERRAL_CREDITS = 250;

/** Découvert accordé pour finir une demande commencée (le serveur refuse au-delà). */
export const OVERDRAFT_CREDITS = 25;
/** Découvert de l'offre Gratuite (2026-11-28 : 50 crédits par mois, découvert réduit). */
export const FREE_OVERDRAFT_CREDITS = 10;

export function overdraftOf(plan: Plan | null): number {
  return plan === "free" ? FREE_OVERDRAFT_CREDITS : OVERDRAFT_CREDITS;
}
/** L'estimation s'affiche sous le champ de Bob au-dessus de ce coût. */
export const ESTIMATE_SHOWN_ABOVE = 10;

/** Estimation à montrer sous le champ, ou `null` pour une demande ordinaire. */
export function shownEstimate(estimate: number | null): number | null {
  return estimate !== null && estimate > ESTIMATE_SHOWN_ABOVE ? estimate : null;
}

/** L'envoi est retenu quand l'estimation dépasse le solde plus le découvert de fin de demande. */
export function exceedsBalance(
  estimate: number | null,
  left: number | null,
  plan: Plan | null,
): boolean {
  if (estimate === null || left === null) return false;
  return estimate > left + overdraftOf(plan);
}

// --- Recalage de l'estimation -------------------------------------------------------------------

/** Demandes gardées pour recaler l'estimation (rapport coût réel / estimé). */
const CALIBRATION_SIZE = 20;
const CALIBRATION_KEY = "bobine.credits.calibration";

/** Rapport coût réel / estimation des dernières demandes, du plus ancien au plus récent. */
export type Calibration = number[];

/** Ajoute une demande terminée (estimation faite avant, crédits décomptés après). */
export function withDemand(history: Calibration, estimated: number, charged: number): Calibration {
  if (estimated <= 0 || charged <= 0) return history;
  return [...history, charged / estimated].slice(-CALIBRATION_SIZE);
}

/**
 * Estimation recalée sur la médiane des dernières demandes de l'utilisateur, bornée entre la
 * moitié et le double (une demande hors norme ne fausse pas toutes les suivantes).
 */
export function calibrated(estimate: number, history: Calibration): number {
  if (history.length === 0) return estimate;
  const sorted = [...history].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const median =
    sorted.length % 2 === 0
      ? ((sorted[mid - 1] ?? 1) + (sorted[mid] ?? 1)) / 2
      : (sorted[mid] ?? 1);
  const ratio = Math.min(2, Math.max(0.5, median));
  return Math.max(1, Math.ceil(estimate * ratio));
}

export function loadCalibration(): Calibration {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(CALIBRATION_KEY) ?? "[]");
    return Array.isArray(parsed)
      ? parsed.filter((n): n is number => typeof n === "number" && Number.isFinite(n) && n > 0)
      : [];
  } catch {
    return [];
  }
}

export function saveCalibration(history: Calibration): void {
  try {
    localStorage.setItem(CALIBRATION_KEY, JSON.stringify(history));
  } catch {
    // Stockage indisponible : l'estimation reste celle du barème.
  }
}

// --- Pack modulable (§2.6) -----------------------------------------------------------------------

/** Bornes d'un achat, en euros TTC (le serveur refuse au-delà). */
export const PACK_MIN_EUR = 5;
export const PACK_MAX_EUR = 1000;
/** Base : 25 crédits par euro TTC. */
export const CREDITS_PER_EUR = 25;
/** Paliers : le bonus s'applique à tout le montant dès que le palier est atteint. Mêmes valeurs que le serveur. */
export const PACK_TIERS: readonly { from: number; bonus: number }[] = [
  { from: 20, bonus: 10 },
  { from: 50, bonus: 20 },
  { from: 100, bonus: 30 },
  { from: 250, bonus: 45 },
  { from: 500, bonus: 60 },
];

/** Montant ramené dans les bornes, en euros entiers. */
export function clampPackAmount(amount: number): number {
  if (!Number.isFinite(amount)) return PACK_MIN_EUR;
  return Math.min(PACK_MAX_EUR, Math.max(PACK_MIN_EUR, Math.round(amount)));
}

/** Bonus en pour cent pour ce montant (0 sous 20 €). */
export function packBonus(amount: number): number {
  let bonus = 0;
  for (const tier of PACK_TIERS) if (amount >= tier.from) bonus = tier.bonus;
  return bonus;
}

/** Crédits reçus pour ce montant TTC, arrondis à l'unité inférieure (250 € donnent 9 062). */
export function packCredits(amount: number): number {
  const euros = clampPackAmount(amount);
  return Math.floor((euros * CREDITS_PER_EUR * (100 + packBonus(euros))) / 100);
}

/** Prix d'un crédit, en centimes d'euro TTC. */
export function creditPriceCents(amount: number): number {
  const euros = clampPackAmount(amount);
  return (euros * 100) / packCredits(euros);
}

/** Crédits offerts par le bonus dans ce montant (ce qui dépasse les 25 crédits par euro). */
export function packBonusCredits(amount: number): number {
  return packCredits(amount) - clampPackAmount(amount) * CREDITS_PER_EUR;
}

/** Prochain palier au-dessus de ce montant, ou `null` au dernier. */
export function nextPackTier(amount: number): { from: number; bonus: number } | null {
  return PACK_TIERS.find((tier) => tier.from > amount) ?? null;
}

/** Montants proposés en cartes (chacun ouvre un palier de bonus, sauf 10 €). */
export const PACK_CHOICES: readonly number[] = [10, 20, 50, 100, 250];
/** Carte mise en avant et choisie à l'ouverture. */
export const RECOMMENDED_PACK = 50;

/**
 * Montant libre tapé : `amount` dans les bornes, sinon `null` ; `outOfRange` seulement pour un
 * nombre tapé hors bornes (un champ vide n'est pas une erreur).
 */
export function readCustomAmount(text: string): { amount: number | null; outOfRange: boolean } {
  const digits = text.replace(/\D/g, "");
  if (!digits) return { amount: null, outOfRange: false };
  const n = Number(digits);
  const inRange = n >= PACK_MIN_EUR && n <= PACK_MAX_EUR;
  return { amount: inRange ? n : null, outOfRange: !inRange };
}

// --- Affichage -----------------------------------------------------------------------------------

/** « 1 240 » avec l'espace fine insécable du français (format de la langue de l'interface). */
export function formatCredits(n: number): string {
  return new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 }).format(n);
}

/** « 40 € », « 1 000 € » : montant en euros entiers dans la langue de l'interface. */
export function formatEuros(amount: number, fractionDigits = 0): string {
  // Le style `currency` de WebKit ne groupe pas les milliers en français (« 1000 € ») : nombre
  // formaté comme les crédits, puis le symbole.
  const number = new Intl.NumberFormat(i18n.language, {
    minimumFractionDigits: fractionDigits,
    maximumFractionDigits: fractionDigits,
  }).format(amount);
  return i18n.language.startsWith("fr") ? `${number} €` : `€${number}`;
}
