/**
 * Langues de Whisper (codes ISO 639-1, sauf `haw`, `jw`, `ln`… : ceux de whisper.cpp), noms donnés
 * par le navigateur dans la langue de l'interface. Les courantes d'abord, les autres par ordre
 * alphabétique de code.
 */
const COMMON_LANGUAGES = [
  "fr",
  "en",
  "es",
  "de",
  "it",
  "pt",
  "nl",
  "ar",
  "zh",
  "ja",
  "ko",
  "ru",
  "pl",
  "tr",
  "uk",
  "hi",
  "sv",
  "da",
  "no",
  "fi",
  "el",
  "cs",
  "ro",
  "hu",
  "he",
  "id",
  "vi",
  "th",
  "ca",
];

const OTHER_LANGUAGES = [
  "af",
  "am",
  "as",
  "az",
  "ba",
  "be",
  "bg",
  "bn",
  "bo",
  "br",
  "bs",
  "cy",
  "eo",
  "et",
  "eu",
  "fa",
  "fo",
  "gl",
  "gu",
  "ha",
  "haw",
  "hr",
  "ht",
  "hy",
  "is",
  "jw",
  "ka",
  "kk",
  "km",
  "kn",
  "la",
  "lb",
  "ln",
  "lo",
  "lt",
  "lv",
  "mg",
  "mi",
  "mk",
  "ml",
  "mn",
  "mr",
  "ms",
  "mt",
  "my",
  "ne",
  "nn",
  "oc",
  "pa",
  "ps",
  "sa",
  "sd",
  "si",
  "sk",
  "sl",
  "sn",
  "so",
  "sq",
  "sr",
  "su",
  "sw",
  "ta",
  "te",
  "tg",
  "tk",
  "tl",
  "tt",
  "ur",
  "uz",
  "yi",
  "yo",
  "yue",
];

/** Toutes les langues que Whisper sait transcrire. */
export const WHISPER_LANGUAGES = [...COMMON_LANGUAGES, ...OTHER_LANGUAGES];

/** « fr » → « Français » (en français), « French » (en anglais). Code inconnu : le code. */
export function languageName(code: string, uiLanguage: string): string {
  let name: string | undefined;
  try {
    name = new Intl.DisplayNames([uiLanguage], { type: "language" }).of(code);
  } catch {
    name = undefined;
  }
  const shown = name && name !== code ? name : code;
  return shown.charAt(0).toLocaleUpperCase(uiLanguage) + shown.slice(1);
}

/** Minuscules sans accents : « Français » et « francais » se valent. */
function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase();
}

/**
 * Langues dont le code, le nom français ou le nom anglais contient `query` (casse et accents
 * ignorés). Ordre : code exact, puis nom (ou code) qui commence par la recherche, puis le reste.
 * Recherche vide : toutes, dans l'ordre de `WHISPER_LANGUAGES`.
 */
export function searchLanguages(query: string): string[] {
  const needle = fold(query.trim());
  if (!needle) return WHISPER_LANGUAGES;
  const ranked: { code: string; rank: number }[] = [];
  for (const code of WHISPER_LANGUAGES) {
    const names = [fold(code), fold(languageName(code, "fr")), fold(languageName(code, "en"))];
    if (!names.some((n) => n.includes(needle))) continue;
    const rank = names[0] === needle ? 0 : names.some((n) => n.startsWith(needle)) ? 1 : 2;
    ranked.push({ code, rank });
  }
  // Tri stable : à rang égal, l'ordre des langues courantes d'abord est conservé.
  return ranked.sort((a, b) => a.rank - b.rank).map((r) => r.code);
}

const LANGUAGE_KEY = "bobine.transcription.language";

/** Dernière langue choisie pour transcrire ; `null` = Automatique (aucun choix ou code inconnu). */
export function readPreferredLanguage(): string | null {
  try {
    const saved = localStorage.getItem(LANGUAGE_KEY);
    return WHISPER_LANGUAGES.find((code) => code === saved) ?? null;
  } catch {
    return null;
  }
}

/** Retient la langue choisie (`null` : Automatique). Réglage de cette machine. */
export function savePreferredLanguage(language: string | null): void {
  try {
    if (language) localStorage.setItem(LANGUAGE_KEY, language);
    else localStorage.removeItem(LANGUAGE_KEY);
  } catch {
    // stockage indisponible : le choix vaut pour la session
  }
}
