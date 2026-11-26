/**
 * Ressorts de l'UI (refonte, docs/ux-refonte/direction.md § 4) : ce qui SE DÉPLACE (Inspector qui
 * glisse, panneau flottant, pastille) suit un ressort plutôt qu'une durée, pour rester
 * interruptible. Exprimés en raideur et amortissement (masse 1), comme `motion` les attend :
 * `transition={SPRING.panel}`.
 *
 * - `panel` : amortissement critique (aucun dépassement), à 1 % de sa cible en ~265 ms.
 * - `snappy` : retour vif d'un petit élément, léger dépassement (après un geste).
 *
 * Côté CSS, `--spring-panel` / `--spring-snappy` (tokens.css) sont la MÊME courbe échantillonnée
 * en `linear()`, avec leur durée `--dur-spring-*` (égalité vérifiée par `motion.test.ts`).
 */
export const SPRING = {
  panel: { type: "spring", stiffness: 625, damping: 50, mass: 1 },
  snappy: { type: "spring", stiffness: 700, damping: 40, mass: 1 },
} as const;

export type SpringName = keyof typeof SPRING;

/** Position (0 → 1) d'un ressort parti au repos, `t` en secondes. */
export function springAt(name: SpringName, t: number): number {
  const { stiffness, damping, mass } = SPRING[name];
  const omega = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  if (zeta >= 1) return 1 - (1 + omega * t) * Math.exp(-omega * t);
  const omegaD = omega * Math.sqrt(1 - zeta * zeta);
  return (
    1 -
    Math.exp(-zeta * omega * t) *
      (Math.cos(omegaD * t) + ((zeta * omega) / omegaD) * Math.sin(omegaD * t))
  );
}

/** Durée jusqu'au repos (écart < 0,5 %, définitivement), en millisecondes arrondies à 10. */
export function springDurationMs(name: SpringName): number {
  let last = 0;
  for (let ms = 0; ms <= 2000; ms++) {
    if (Math.abs(1 - springAt(name, ms / 1000)) >= 0.005) last = ms;
  }
  return Math.ceil((last + 1) / 10) * 10;
}

/** Courbe CSS `linear()` équivalente, sur `springDurationMs`, en `steps` segments. */
export function springLinear(name: SpringName, steps = 20): string {
  const duration = springDurationMs(name) / 1000;
  const points: string[] = [];
  for (let i = 0; i <= steps; i++) {
    const value = i === steps ? 1 : springAt(name, (duration * i) / steps);
    points.push(String(Math.round(value * 1000) / 1000));
  }
  return `linear(${points.join(", ")})`;
}
