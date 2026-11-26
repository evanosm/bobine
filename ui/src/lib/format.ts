import i18n from "../i18n";

/**
 * Nombre affiché dans la langue de l'interface (virgule en français), avec exactement
 * `digits` décimales, sans séparateur de milliers ni signe moins typographique : le texte
 * doit pouvoir être relu tel quel par un champ (`parseNumber`).
 */
export function formatNumber(value: number, digits: number, language = i18n.language): string {
  return new Intl.NumberFormat(language, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
    useGrouping: false,
  })
    .format(value)
    .replace("−", "-");
}

/** Relit un nombre tapé ou affiché : virgule ou point décimal. `NaN` si illisible. */
export function parseNumber(text: string): number {
  const cleaned = text.trim().replace("−", "-").replace(",", ".");
  return cleaned === "" ? Number.NaN : Number(cleaned);
}
