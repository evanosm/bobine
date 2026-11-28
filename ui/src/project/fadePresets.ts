import type { Clip, Command_Deserialize, Rational } from "../bindings";
import { secondsToFlicks, snapToFrame } from "../time";
import { fadeSeconds } from "./clipTiming";

/**
 * Fondus en vignettes (Scène, règle 6) : aucun, court, moyen, long. Une vignette pose le fondu
 * d'entrée ET de sortie en une transaction, chacun borné à la moitié du clip. Module pur (testé).
 */
export const FADE_PRESETS = [
  { id: "none", seconds: 0 },
  { id: "short", seconds: 0.25 },
  { id: "medium", seconds: 0.5 },
  { id: "long", seconds: 1 },
] as const;

export type FadePresetId = (typeof FADE_PRESETS)[number]["id"];

/** Durée posée sur un bord : la demande, bornée à la moitié du clip, alignée sur une image. */
function edgeSeconds(clip: Clip, seconds: number, fps: Rational): number {
  const half = clip.duration / 2 / secondsToFlicks(1);
  return snapToFrame(Math.min(seconds, half), fps);
}

export function fadePresetCommands(
  clips: Clip[],
  seconds: number,
  fps: Rational,
): Command_Deserialize[] {
  return clips.map((clip) => {
    const fade = { duration: secondsToFlicks(edgeSeconds(clip, seconds, fps)), curve: null };
    return { type: "SetClipFade", clips: [clip.id], fade_in: fade, fade_out: fade };
  });
}

/** La vignette que portent TOUS les clips (mêmes fondus aux deux bords), sinon `null`. */
export function fadePresetOf(clips: Clip[], fps: Rational): FadePresetId | null {
  if (clips.length === 0) return null;
  const halfFrame = (fps.den / fps.num) * 0.5;
  const found = FADE_PRESETS.find((preset) =>
    clips.every((clip) => {
      const { fadeIn, fadeOut } = fadeSeconds(clip);
      const want = edgeSeconds(clip, preset.seconds, fps);
      return Math.abs(fadeIn - want) < halfFrame && Math.abs(fadeOut - want) < halfFrame;
    }),
  );
  return found?.id ?? null;
}
