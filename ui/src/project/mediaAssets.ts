import { commands, events } from "../bindings";
import { createStore } from "../lib/store";
import { levelFor, type Peaks, peakLevels } from "./peaks";

/**
 * Vignettes et waveforms, chargées à la demande depuis Rust et gardées en mémoire.
 * `assetsVersion` change à chaque arrivée : la timeline et le panneau Médias se redessinent.
 */
export const assetsVersion = createStore(0);
const bump = () => assetsVersion.set((v) => v + 1);

// --- Waveforms -----------------------------------------------------------------------------

/** Niveaux de détail d'un flux (`peakLevels`), du plus fin au plus grossier. */
const waveforms = new Map<string, Peaks[] | "loading" | "missing">();

/**
 * Pics min/max (alternés) d'un flux audio au niveau de détail adapté à `pxPerSecond`,
 * `null` tant qu'ils ne sont pas prêts.
 */
export function waveform(media: string, stream: number, pxPerSecond: number): Peaks | null {
  const key = `${media}:${stream}`;
  const known = waveforms.get(key);
  if (known === undefined) {
    waveforms.set(key, "loading");
    void commands
      .getAudioAnalysis(media, stream)
      .then((analysis) => {
        if (!analysis) {
          waveforms.set(key, "missing");
          return;
        }
        const w = analysis.waveform;
        waveforms.set(
          key,
          peakLevels({
            bucketsPerSecond: w.sample_rate / w.bucket_frames,
            peaks: Int8Array.from(w.peaks),
          }),
        );
        bump();
      })
      .catch(() => waveforms.set(key, "missing"));
    return null;
  }
  return Array.isArray(known) ? levelFor(known, pxPerSecond) : null;
}

// --- Vignettes -----------------------------------------------------------------------------

/** Hauteur des vignettes demandées (pixels) ; elles sont mises à l'échelle au dessin. */
export const THUMB_HEIGHT = 64;
const MAX_THUMBS = 400;

const thumbs = new Map<string, ImageBitmap | "loading" | "missing">();
const queue: { key: string; media: string; seconds: number }[] = [];
let running = 0;
/** Deux vignettes en parallèle au plus : Rust les décode une par une de toute façon. */
const PARALLEL = 2;

export function decodeBase64(text: string): Uint8ClampedArray<ArrayBuffer> {
  const binary = atob(text);
  const bytes = new Uint8ClampedArray(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function pump(): void {
  while (running < PARALLEL && queue.length > 0) {
    // Les demandes les plus récentes d'abord : ce qui est à l'écran maintenant.
    const job = queue.pop();
    if (!job) break;
    running += 1;
    void commands
      .getThumbnail(job.media, Math.round(job.seconds * 705_600_000), THUMB_HEIGHT)
      .then(async (thumb) => {
        if (!thumb) {
          thumbs.set(job.key, "missing");
          return;
        }
        const data = new ImageData(decodeBase64(thumb.rgba_base64), thumb.width, thumb.height);
        thumbs.set(job.key, await createImageBitmap(data));
        evict();
        bump();
      })
      .catch(() => thumbs.set(job.key, "missing"))
      .finally(() => {
        running -= 1;
        pump();
      });
  }
}

function evict(): void {
  while (thumbs.size > MAX_THUMBS) {
    const oldest = thumbs.keys().next().value;
    if (oldest === undefined) break;
    const value = thumbs.get(oldest);
    if (value instanceof ImageBitmap) value.close();
    thumbs.delete(oldest);
  }
}

/**
 * Vignette d'un média à `seconds` (temps du média, arrondi à `quantum` secondes pour que les
 * demandes voisines partagent la même image). `null` tant qu'elle n'est pas prête.
 */
export function thumbnail(media: string, seconds: number, quantum = 0.1): ImageBitmap | null {
  const t = Math.max(0, Math.floor(seconds / quantum) * quantum);
  const key = `${media}:${t.toFixed(2)}`;
  const known = thumbs.get(key);
  if (known === undefined) {
    thumbs.set(key, "loading");
    queue.push({ key, media, seconds: t });
    // On ne garde que les demandes récentes : défiler vite ne doit pas créer une file infinie.
    if (queue.length > 60) {
      for (const dropped of queue.splice(0, queue.length - 60)) thumbs.delete(dropped.key);
    }
    pump();
    return null;
  }
  return known instanceof ImageBitmap ? known : null;
}

/** À appeler une fois au lancement : un proxy ou une analyse qui finit relance ce qui manquait. */
export function startMediaAssetsSync(): void {
  void events.mediaStatusChanged.listen(() => {
    for (const [key, value] of waveforms) if (value === "missing") waveforms.delete(key);
    for (const [key, value] of thumbs) if (value === "missing") thumbs.delete(key);
    bump();
  });
}
