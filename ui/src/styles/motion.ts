/**
 * Tokens de mouvement pour `motion` (JS), qui ne lit pas les variables CSS : mêmes valeurs que
 * `--dur-*` et `--ease-out` de `tokens.css` (égalité vérifiée par `motion.test.ts`).
 */
export const DUR = {
  fast: 0.12,
  base: 0.2,
  slide: 0.24,
  drawer: 0.26,
  slow: 0.28,
  reveal: 0.64,
} as const;

export const EASE_OUT = [0.23, 1, 0.32, 1] as const;
