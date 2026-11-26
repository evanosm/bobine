import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import en from "../../locales/en.json";
import fr from "../../locales/fr.json";

export const LANGUAGES = ["fr", "en"] as const;
export type Language = (typeof LANGUAGES)[number];

const STORAGE_KEY = "editor.language";

/** Langue du système par défaut, sinon la dernière choisie par l'utilisateur. */
function initialLanguage(): Language {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "fr" || saved === "en") return saved;
  } catch {
    // stockage indisponible : on retombe sur la langue du système
  }
  return navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en";
}

export function setLanguage(language: Language): void {
  void i18next.changeLanguage(language);
  document.documentElement.lang = language;
  try {
    localStorage.setItem(STORAGE_KEY, language);
  } catch {
    // pas grave : la langue ne sera simplement pas mémorisée
  }
}

void i18next.use(initReactI18next).init({
  resources: { fr: { translation: fr }, en: { translation: en } },
  lng: initialLanguage(),
  fallbackLng: "en",
  interpolation: { escapeValue: false }, // React échappe déjà
  returnNull: false,
});
// Hors navigateur (tests), pas de document.
if (typeof document !== "undefined") document.documentElement.lang = i18next.language;

export default i18next;

/**
 * Traduction d'une clé CALCULÉE (registre de panneaux, codes d'erreur, libellés d'actions).
 * Les clés écrites en dur passent par `t("…")`, typé : une faute de frappe ne compile pas.
 * Ici la clé vient d'une donnée ; le test `locales.test.ts` vérifie que FR et EN ont les
 * mêmes clés, et `exists` évite d'afficher une clé brute.
 */
export function tk(key: string, values?: Record<string, unknown>): string {
  const translate = i18next.t as unknown as (k: string, v?: Record<string, unknown>) => string;
  return translate(key, values);
}
