import {
  type AccountFailure,
  type AccountView_Serialize as AccountView,
  type Consents_Serialize as Consents,
  commands,
  type Plan,
  type PricingTarget,
  type Referral_Serialize as Referral,
  type MonthlyUsage_Serialize as Usage,
} from "../../bindings";
import i18n, { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { track } from "../../lib/track";

/**
 * Compte Bobine côté UI (V8) : état du compte lu dans Rust (`account_status`, sans réseau),
 * consommation du mois (`get_usage`), consentement de mesure. Rien ici n'est nécessaire au
 * montage : sans service de compte, la zone l'explique et le reste de l'app ne change pas.
 */
export const accountDialogOpen = createStore(false);
export const accountStore = createStore<AccountView | null>(null);
export const usageStore = createStore<
  { state: "idle" } | { state: "loading" } | { state: "error" } | { state: "ready"; usage: Usage }
>({ state: "idle" });
/** `undefined` avant la lecture, `null` tant que la question n'a pas reçu de réponse. */
export const consentStore = createStore<boolean | null | undefined>(undefined);

export function isAccountFailure(error: unknown): error is AccountFailure {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

/** Message traduit d'un échec du compte (`account.errors.<code>`). */
export function accountErrorText(error: unknown): string {
  return isAccountFailure(error) ? tk(`account.errors.${error.code}`) : tk("account.errors.server");
}

export function openAccount(): void {
  accountDialogOpen.set(true);
}

/** Relit l'état local ; avec `network`, renouvelle session et droits sur le serveur. */
export async function loadAccount(network = false): Promise<void> {
  accountStore.set(await commands.accountStatus());
  if (!network || !accountStore.get()?.configured) return;
  try {
    accountStore.set(await commands.refreshAccount());
  } catch {
    // Hors ligne : l'état local (jeton gardé, période de grâce) reste affiché.
  }
}

export async function loadUsage(): Promise<void> {
  if (!accountStore.get()?.signed_in) {
    usageStore.set({ state: "idle" });
    return;
  }
  usageStore.set({ state: "loading" });
  try {
    usageStore.set({ state: "ready", usage: await commands.getUsage() });
  } catch {
    usageStore.set({ state: "error" });
  }
}

export async function loadConsent(): Promise<void> {
  consentStore.set(await commands.getTelemetryConsent().catch(() => true));
}

export async function setConsent(consent: boolean): Promise<void> {
  consentStore.set(consent);
  await commands.setTelemetryConsent(consent).catch(() => undefined);
  // Connecté : le choix est gardé sur le compte (docs/compte/consentements.md).
  if (accountStore.get()?.signed_in) {
    const saved = await commands.setAccountUsageConsent(consent).catch(() => null);
    if (saved) accountConsentsStore.set(saved);
  }
}

/** Consentements du compte connecté (`null` sans compte ou avant la lecture). */
export const accountConsentsStore = createStore<Consents | null>(null);

/**
 * Mesure d'usage du compte, à suivre dans l'app : `null` = rien à changer (jamais demandé, ou
 * déjà le même choix sur l'appareil).
 */
export function usageToFollow(
  consents: Consents | null,
  local: boolean | null | undefined,
): boolean | null {
  const usage = consents?.usage ?? null;
  return usage === null || usage === local ? null : usage;
}

/**
 * Relit les consentements du compte (lancement, connexion, retour dans l'app). La mesure d'usage
 * suit le choix du compte : la carte de l'accueil disparaît. `required` : Rust ouvre la page de
 * l'accord, une fois par session.
 */
export async function loadAccountConsents(): Promise<void> {
  if (!accountStore.get()?.signed_in) {
    accountConsentsStore.set(null);
    return;
  }
  const consents = await commands.getAccountConsents().catch(() => null);
  if (!consents) return;
  accountConsentsStore.set(consents);
  const follow = usageToFollow(consents, consentStore.get());
  if (follow !== null) {
    consentStore.set(follow);
    await commands.setTelemetryConsent(follow).catch(() => undefined);
  }
}

/** Ouvre la page de l'accord (refus `consent_required`). */
export function openConsentPage(): void {
  void commands.openConsent().catch((error) => notify("error", accountErrorText(error)));
}

/**
 * Ouvre les offres du site (ou la section des packs) ; `source` nourrit l'entonnoir
 * (`checkout_started`). Au retour dans l'app, le focus de la fenêtre relit droits et compteurs.
 */
export async function openPricing(source: string, target: PricingTarget = "plans"): Promise<void> {
  track("checkout_started", { source, target });
  try {
    await commands.openPricing(target);
  } catch (error) {
    notify("error", accountErrorText(error));
  }
}

/** Relit droits et compteurs (retour d'un achat, fin d'une demande à l'agent). */
export async function refreshCredits(): Promise<void> {
  await loadAccount(true);
  await loadUsage();
}

/** Écran d'achat de crédits (pack modulable) ouvert. */
export const buyCreditsOpen = createStore(false);

/** Ouvre l'écran d'achat ; `source` nourrit l'entonnoir comme `openPricing`. */
export function openBuyCredits(source: string): void {
  track("paywall_shown", { source, target: "credits" });
  buyCreditsOpen.set(true);
}

/**
 * Achète `amount` euros TTC de crédits : le serveur calcule les crédits et crée la transaction,
 * le paiement s'ouvre dans le navigateur. Au retour, le focus relit le solde. Renvoie `null`, ou
 * la phrase d'erreur que l'écran d'achat affiche lui-même.
 */
export async function buyCredits(amount: number): Promise<string | null> {
  track("checkout_started", { source: "credits", target: "credits", amount });
  try {
    await commands.buyCredits(amount);
    return null;
  } catch (error) {
    return accountErrorText(error);
  }
}

/** Parrainage du compte, lu à l'ouverture de la fenêtre du compte. */
export const referralStore = createStore<Referral | null>(null);

export async function loadReferral(): Promise<void> {
  if (!accountStore.get()?.signed_in) return;
  try {
    referralStore.set(await commands.getReferral());
  } catch {
    // Hors ligne ou serveur ancien : la ligne de parrainage ne s'affiche pas.
  }
}

/** Part du quota consommée, entre 0 et 1 (limite nulle : tout est consommé). */
export function usedShare(counter: { used: number; limit: number }): number {
  if (counter.limit <= 0) return 1;
  return Math.min(1, counter.used / counter.limit);
}

/** Ouvre une page du site : compte (carte bancaire, abonnement), parrainage, CGV ou confidentialité. */
export async function openSitePage(
  target: "account" | "referral" | "terms" | "privacy" | "bob_video",
): Promise<void> {
  try {
    await commands.openPricing(target);
  } catch (error) {
    notify("error", accountErrorText(error));
  }
}

/** Offre effective (gratuite tant que les droits ne sont pas lus). */
export function planOf(account: AccountView): Plan {
  return account.access.status === "free" ? "free" : account.access.claims.plan;
}

/** Bob peut faire analyser les rushes par le modèle vidéo : compte connecté dont le jeton porte l'accord `video`. */
export function videoAllowed(account: AccountView | null): boolean {
  if (!account?.signed_in || account.access.status === "free") return false;
  return account.access.claims.video;
}

/** Lettre de l'avatar : première lettre du prénom, sinon de l'adresse, en capitale. */
export function initialOf(name: string | null): string {
  const first = name?.trim().charAt(0) ?? "";
  return first ? first.toLocaleUpperCase() : "?";
}

/**
 * Prénom probable lu dans l'adresse (`evan.osmont@…` → « Evan ») : proposé à la connexion et
 * affiché tant que l'utilisateur n'en a pas donné. Rien si la partie avant `@` n'a pas l'air
 * d'un prénom (chiffres, une seule lettre, mot trop long).
 */
export function guessFirstName(email: string | null): string | null {
  const local = email?.split("@")[0] ?? "";
  const word = local.split(/[._+-]/)[0] ?? "";
  if (!/^\p{L}{2,20}$/u.test(word)) return null;
  return word.charAt(0).toLocaleUpperCase() + word.slice(1).toLocaleLowerCase();
}

/** Prénom à afficher : celui donné par l'utilisateur, sinon celui lu dans l'adresse. */
export function firstNameOf(account: AccountView | null): string | null {
  if (!account?.signed_in) return null;
  return account.first_name ?? guessFirstName(account.email);
}

/** « Bonjour Evan », « Bonsoir » après 18 h ; sans prénom, la salutation seule. */
export function greetingOf(name: string | null, now: Date = new Date()): string {
  const evening = now.getHours() >= 18 || now.getHours() < 4;
  if (!name) return evening ? i18n.t("greeting.evening") : i18n.t("greeting.day");
  return evening ? i18n.t("greeting.eveningName", { name }) : i18n.t("greeting.dayName", { name });
}

/** Enregistre le prénom dans le compte (vide : l'efface). */
export async function saveFirstName(name: string): Promise<boolean> {
  try {
    accountStore.set(await commands.setFirstName(name));
    return true;
  } catch (error) {
    notify("error", accountErrorText(error));
    return false;
  }
}

/**
 * Rappel du compte sur le logo de lancement (`public/splash-account.js`, lu avant React) : le
 * prénom, l'initiale et l'offre du dernier lancement. Rien n'est gardé sans connexion.
 */
export const SPLASH_ACCOUNT_KEY = "bobine.splash.account";

export function rememberForSplash(account: AccountView | null): void {
  if (!account) return;
  try {
    if (!account.signed_in) {
      localStorage.removeItem(SPLASH_ACCOUNT_KEY);
      return;
    }
    const name = firstNameOf(account);
    const plan = planOf(account);
    localStorage.setItem(
      SPLASH_ACCOUNT_KEY,
      JSON.stringify({
        name,
        lead: i18n.t("splash.welcome"),
        plan: plan === "free" ? null : tk(`account.plans.${plan}`),
      }),
    );
  } catch {
    // Stockage indisponible : le lancement se passe du rappel.
  }
}

/** Garde les chiffres d'une saisie de code (collé avec espaces ou tirets), 10 au plus. */
export function cleanCode(input: string): string {
  return input.replace(/\D/g, "").slice(0, 10);
}

/** Supabase envoie 6 à 10 chiffres selon le réglage du projet : le serveur tranche le reste. */
export function isCompleteCode(code: string): boolean {
  return /^\d{6,10}$/.test(code);
}

export async function signOut(): Promise<void> {
  accountStore.set(await commands.signOut());
  usageStore.set({ state: "idle" });
  referralStore.set(null);
}

/** Bandeau « paiement refusé » fermé pour cette session (il revient au prochain lancement). */
export const pastDueDismissed = createStore(false);
