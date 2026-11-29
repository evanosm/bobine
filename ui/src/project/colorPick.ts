import { commands } from "../bindings";
import i18n from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { run } from "./dispatch";
import { type StackOwner, setEffectCommand } from "./effectStack";
import { playheadStore } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Pipette (2026-11-29) : la couleur d'une option d'effet (clé chroma surtout) prise d'un clic sur
 * l'image du viewer. L'image lue est rendue par le MOTEUR, sous la tête de lecture, avec l'effet
 * visé COUPÉ : on lit le vert d'origine, pas l'image déjà détourée.
 */
export type ColorPick = { owner: StackOwner; effect: string; option: string };

/** Pipette en attente d'un clic sur l'image ; `null` = pas de pipette. */
export const colorPickStore = createStore<ColorPick | null>(null);

/** Plus grand côté de l'image lue : assez pour viser une couleur, rendu rapide. */
const SAMPLE_SIDE = 512;

/** Moyenne des pixels autour de (x, y) dans une image RGBA, en « #rrggbb » (3 × 3, bornée au bord). */
export function averageHex(
  data: Uint8ClampedArray,
  width: number,
  height: number,
  x: number,
  y: number,
): string {
  const sum = [0, 0, 0];
  let count = 0;
  for (let dy = -1; dy <= 1; dy++) {
    for (let dx = -1; dx <= 1; dx++) {
      const px = Math.min(width - 1, Math.max(0, Math.round(x) + dx));
      const py = Math.min(height - 1, Math.max(0, Math.round(y) + dy));
      const at = (py * width + px) * 4;
      for (let c = 0; c < 3; c++) sum[c] = (sum[c] ?? 0) + (data[at + c] ?? 0);
      count++;
    }
  }
  return `#${sum
    .map((v) =>
      Math.round(v / count)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

/** Pixels RGBA d'une image PNG en base64 (décodée par la webview). */
async function pixelsOf(png: string): Promise<{ data: Uint8ClampedArray; w: number; h: number }> {
  const image = new Image();
  image.src = `data:image/png;base64,${png}`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("canvas 2d");
  context.drawImage(image, 0, 0);
  return {
    data: context.getImageData(0, 0, canvas.width, canvas.height).data,
    w: canvas.width,
    h: canvas.height,
  };
}

/**
 * Lit la couleur au point (`nx`, `ny`) du cadre (0 à 1 sur chaque axe) et la pose sur l'option
 * visée, en une transaction annulable. Hors du cadre : rien.
 */
export async function pickColorAt(pick: ColorPick, nx: number, ny: number): Promise<void> {
  if (nx < 0 || nx > 1 || ny < 0 || ny > 1) return;
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const scale = SAMPLE_SIDE / Math.max(sequence.width, sequence.height);
  // Même rapport que la séquence : le moteur ne recadre rien.
  const width = Math.max(1, Math.round(sequence.width * scale));
  const height = Math.max(1, Math.round(sequence.height * scale));
  const time = secondsToFlicks(snapToFrame(playheadStore.get().seconds, sequence.fps));
  try {
    const images = await commands.renderEffectThumbs({
      width,
      height,
      variants: [
        {
          commands: [setEffectCommand(pick.owner, pick.effect, { enabled: false })],
          times: [time],
        },
      ],
    });
    const png = images?.[0];
    if (!png) {
      // Rendu remplacé par une planche de vignettes plus récente : un nouveau clic suffit.
      notify("info", i18n.t("effects.pickRetry"));
      return;
    }
    const { data, w, h } = await pixelsOf(png);
    const hex = averageHex(data, w, h, nx * (w - 1), ny * (h - 1));
    await run("effects.history.set", [
      setEffectCommand(pick.owner, pick.effect, { options: { [pick.option]: hex } }),
    ]);
  } catch (error) {
    reportIpcError(error);
  }
}
