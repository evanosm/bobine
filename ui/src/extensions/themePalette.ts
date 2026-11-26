import type { Theme as ExtensionTheme } from "../bindings";
import type { ResolvedTheme } from "../styles/theme";
import tokensCss from "../styles/tokens.css?raw";

/**
 * Couleurs d'une vignette du sélecteur de thème : ce que le thème donne VRAIMENT dans le mode
 * résolu (fond, surface, texte, accent). Les tokens par défaut viennent de `tokens.css` lui-même
 * (« Bobine »), le thème s'y superpose comme sur `<html>` (`applyTheme`), et les `var(--…)` sont
 * remplacées comme le ferait le navigateur : la vignette ne peut pas mentir sur le résultat.
 */
export type Swatch = { bg: string; surface: string; fg: string; muted: string; accent: string };

type Tokens = Record<string, string>;

/** Déclarations `--x: valeur;` d'un bloc sans accolade imbriquée. */
function declarations(body: string): Tokens {
  const out: Tokens = {};
  for (const part of body.split(";")) {
    const match = /^\s*(--[\w-]+)\s*:\s*([\s\S]+?)\s*$/.exec(part);
    if (match?.[1] && match[2]) out[match[1]] = match[2].replace(/\s+/g, " ");
  }
  return out;
}

/** Tokens de `tokens.css` pour chaque mode : `@theme` et `:root`, plus `[data-theme="light"]`. */
export function defaultTokens(css: string = tokensCss): Record<ResolvedTheme, Tokens> {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const dark: Tokens = {};
  const light: Tokens = {};
  const block = /(@theme|:root\[data-theme="light"\]|:root)\s*\{([^{}]*)\}/g;
  for (const [, selector, body = ""] of text.matchAll(block)) {
    const values = declarations(body);
    if (selector === ':root[data-theme="light"]') Object.assign(light, values);
    else Object.assign(dark, values);
  }
  return { dark, light: { ...dark, ...light } };
}

const DEFAULTS = defaultTokens();

/** Remplace les `var(--x)` (et `var(--x, repli)`) jusqu'à une valeur finale. */
export function resolveValue(value: string, tokens: Tokens, depth = 0): string {
  if (depth > 12) return value;
  return value.replace(/var\(\s*(--[\w-]+)\s*(?:,\s*([^()]*))?\)/g, (_, name: string, fallback) => {
    const next = tokens[name] ?? (typeof fallback === "string" ? fallback : undefined);
    return next === undefined ? "transparent" : resolveValue(next, tokens, depth + 1);
  });
}

/** Les couleurs de la vignette ; `theme` absent = Bobine (tokens par défaut). */
export function swatchOf(theme: ExtensionTheme | null, mode: ResolvedTheme): Swatch {
  const own = theme ? (mode === "light" ? theme.light : theme.dark) : undefined;
  const tokens: Tokens = { ...DEFAULTS[mode] };
  for (const [token, value] of Object.entries(own ?? {})) {
    if (value !== undefined) tokens[token] = value;
  }
  const get = (token: string) => resolveValue(`var(${token})`, tokens);
  return {
    bg: get("--color-bg"),
    surface: get("--color-surface"),
    fg: get("--color-fg"),
    muted: get("--color-fg-muted"),
    accent: get("--color-accent-solid"),
  };
}
