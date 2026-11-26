/** Pics min/max (alternés) d'un flux audio, `bucketsPerSecond` seaux par seconde. */
export type Peaks = { bucketsPerSecond: number; peaks: Int8Array };

/**
 * Niveaux de détail d'une waveform (audit timeline-6) : chaque niveau fusionne les seaux du
 * précédent deux à deux (min des min, max des max). Le premier est la waveform complète. Une
 * timeline dézoomée lit un niveau grossier au lieu de parcourir tous les seaux à chaque image.
 */
export function peakLevels(base: Peaks): Peaks[] {
  const levels = [base];
  let current = base;
  // On s'arrête vers un seau par seconde : le zoom minimal de la timeline est 1 px/s.
  while (current.bucketsPerSecond >= 2 && current.peaks.length >= 4) {
    const src = current.peaks;
    const count = Math.ceil(src.length / 4);
    const next = new Int8Array(count * 2);
    for (let i = 0; i < count; i++) {
      const a = i * 4;
      const lo = src[a] ?? 0;
      const hi = src[a + 1] ?? 0;
      next[i * 2] = Math.min(lo, src[a + 2] ?? lo);
      next[i * 2 + 1] = Math.max(hi, src[a + 3] ?? hi);
    }
    current = { bucketsPerSecond: current.bucketsPerSecond / 2, peaks: next };
    levels.push(current);
  }
  return levels;
}

/** Le niveau le plus grossier qui garde encore au moins un seau par pixel. */
export function levelFor(levels: Peaks[], pxPerSecond: number): Peaks | null {
  let best = levels[0] ?? null;
  for (const level of levels) if (level.bucketsPerSecond >= pxPerSecond) best = level;
  return best;
}
