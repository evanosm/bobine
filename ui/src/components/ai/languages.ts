/**
 * Langues proposées pour confirmer celle d'une transcription. Codes de Whisper (ISO 639-1 sauf
 * exceptions), noms donnés par le navigateur dans la langue de l'interface.
 */
export const COMMON_LANGUAGES = [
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

/** Langues à proposer : celles détectées d'abord (dans leur ordre), puis les courantes. */
export function languageChoices(detected: string[]): string[] {
  return [...new Set([...detected, ...COMMON_LANGUAGES])];
}
