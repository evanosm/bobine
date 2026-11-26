import { commands, type FileInfo } from "../bindings";
import { createStore } from "../lib/store";
import { decodeBase64 } from "../project/mediaAssets";

/**
 * Métadonnées, formes d'onde et vignettes des fichiers du panneau Fichiers (0.3), demandées à
 * Rust à la demande et gardées en mémoire. `fileAssetsVersion` change à chaque arrivée : les
 * lignes visibles se redessinent. Les demandes les plus récentes passent d'abord (ce qui est à
 * l'écran maintenant), une à la fois : Rust lit un fichier à la fois de toute façon.
 */
export const fileAssetsVersion = createStore(0);
let bumpScheduled = false;
/** Un seul rendu par image même si dix réponses arrivent d'un coup. */
function bump(): void {
  if (bumpScheduled) return;
  bumpScheduled = true;
  requestAnimationFrame(() => {
    bumpScheduled = false;
    fileAssetsVersion.set((v) => v + 1);
  });
}

// --- Métadonnées ---------------------------------------------------------------------------

const infos = new Map<string, FileInfo>();
const infoWanted = new Set<string>();
let infoQueue: string[] = [];
let infoRunning = false;
const INFO_BATCH = 24;

/** Métadonnées connues (lecture seule, pour le tri et les filtres). */
export function knownInfos(): ReadonlyMap<string, FileInfo> {
  return infos;
}

export function fileInfo(path: string): FileInfo | undefined {
  return infos.get(path);
}

/** Demande les métadonnées de fichiers (déjà connues ou demandées : ignorées). */
export function requestInfo(paths: readonly string[]): void {
  const fresh = paths.filter((p) => !infos.has(p) && !infoWanted.has(p));
  if (fresh.length === 0) return;
  for (const p of fresh) infoWanted.add(p);
  // Les plus récentes devant : elles sont à l'écran.
  infoQueue = [...fresh, ...infoQueue];
  pumpInfo();
}

function pumpInfo(): void {
  if (infoRunning || infoQueue.length === 0) return;
  infoRunning = true;
  const batch = infoQueue.splice(0, INFO_BATCH);
  void commands
    .browserInfo(batch)
    .then((list) => {
      for (const info of list) infos.set(info.path, info);
      bump();
    })
    .catch(() => {})
    .finally(() => {
      for (const p of batch) infoWanted.delete(p);
      infoRunning = false;
      pumpInfo();
    });
}

// --- Formes d'onde -------------------------------------------------------------------------

const waves = new Map<string, Uint8Array | "loading" | "missing">();
const waveQueue: string[] = [];
let waveRunning = false;

/** Niveaux 0..255 de la forme d'onde, `null` tant qu'elle n'est pas prête ou sans son. */
export function waveformOf(path: string): Uint8Array | null {
  const known = waves.get(path);
  if (known === undefined) {
    waves.set(path, "loading");
    waveQueue.push(path);
    // Défiler vite ne crée pas une file infinie : seules les dernières demandes restent.
    if (waveQueue.length > 40) {
      for (const dropped of waveQueue.splice(0, waveQueue.length - 40)) waves.delete(dropped);
    }
    pumpWave();
    return null;
  }
  return known instanceof Uint8Array ? known : null;
}

function pumpWave(): void {
  if (waveRunning) return;
  const path = waveQueue.pop();
  if (!path) return;
  waveRunning = true;
  void commands
    .browserWaveform(path)
    .then((levels) => {
      waves.set(path, levels ? Uint8Array.from(levels) : "missing");
      bump();
    })
    .catch(() => waves.set(path, "missing"))
    .finally(() => {
      waveRunning = false;
      pumpWave();
    });
}

// --- Vignettes -----------------------------------------------------------------------------

const thumbs = new Map<string, ImageBitmap | "loading" | "missing">();
const thumbQueue: { key: string; path: string; ms: number; height: number }[] = [];
let thumbRunning = 0;
const MAX_THUMBS = 300;

/**
 * Vignette d'un fichier à `ms` (arrondi au dixième de seconde), `null` tant qu'elle n'est pas
 * prête. Hauteur demandée en pixels (doublée par l'appelant pour un écran Retina).
 */
export function fileThumbnail(path: string, ms: number, height: number): ImageBitmap | null {
  const rounded = Math.max(0, Math.floor(ms / 100) * 100);
  const key = `${path}|${rounded}|${height}`;
  const known = thumbs.get(key);
  if (known === undefined) {
    thumbs.set(key, "loading");
    thumbQueue.push({ key, path, ms: rounded, height });
    if (thumbQueue.length > 40) {
      for (const dropped of thumbQueue.splice(0, thumbQueue.length - 40))
        thumbs.delete(dropped.key);
    }
    pumpThumb();
    return null;
  }
  return known instanceof ImageBitmap ? known : null;
}

function pumpThumb(): void {
  while (thumbRunning < 2 && thumbQueue.length > 0) {
    const job = thumbQueue.pop();
    if (!job) break;
    thumbRunning += 1;
    void commands
      .browserThumbnail(job.path, job.ms, job.height)
      .then(async (thumb) => {
        if (!thumb) {
          thumbs.set(job.key, "missing");
          return;
        }
        const data = new ImageData(decodeBase64(thumb.rgba_base64), thumb.width, thumb.height);
        thumbs.set(job.key, await createImageBitmap(data));
        while (thumbs.size > MAX_THUMBS) {
          const oldest = thumbs.keys().next().value;
          if (oldest === undefined) break;
          const value = thumbs.get(oldest);
          if (value instanceof ImageBitmap) value.close();
          thumbs.delete(oldest);
        }
        bump();
      })
      .catch(() => thumbs.set(job.key, "missing"))
      .finally(() => {
        thumbRunning -= 1;
        pumpThumb();
      });
  }
}

// --- Mise en forme -------------------------------------------------------------------------

/** Durée courte et lisible : « 0,8 s », « 12 s », « 3:05 », « 1:02:30 ». */
export function formatDuration(ms: number, language: string): string {
  if (ms < 10_000) {
    const seconds = new Intl.NumberFormat(language, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }).format(ms / 1000);
    return `${seconds} s`;
  }
  const total = Math.round(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : m > 0 ? `${m}:${pad(s)}` : `${s} s`;
}

/** Taille en octets, unités décimales comme le Finder (« 1,2 Mo » / « 1.2 MB »). */
export function formatSize(bytes: number, language: string, units: readonly string[]): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  const text = new Intl.NumberFormat(language, { maximumFractionDigits: digits }).format(value);
  return `${text} ${units[unit] ?? ""}`;
}

export function formatDate(ms: number, language: string): string {
  if (ms <= 0) return "";
  return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(ms),
  );
}
