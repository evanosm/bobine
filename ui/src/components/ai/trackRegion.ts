import { type Clip, commands, type Sequence, type TrackRegion } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore, newId } from "../../lib/store";
import { run } from "../../project/dispatch";
import type { Drawn } from "../../project/maskTools";
import { playheadStore } from "../../project/playhead";
import { activeSequence, projectStore } from "../../project/useProject";
import { selectClips, selectionStore } from "../../state/selection";
import { flicksToSeconds, formatTimecode, secondsToFlicks, snapToFrame } from "../../time";

/**
 * « Suivre une zone » (2026-11-30) : on trace un cadre sur l'image d'un clip vidéo, le Rust suit
 * la zone en avant et en arrière (corrélation de motif, sans modèle, processus à part) et en fait
 * un objet nul animé (`plan_track`, le même calcul que `apply_preset` `track` de Bob), posé en
 * UNE transaction annulable. On y lie ensuite ce qu'on veut : un calque par « Parent », un masque
 * par « Suit ».
 */

/** Clip dont on trace la zone (le viewer montre alors l'outil cadre), `null` sinon. */
export const trackRegionStore = createStore<string | null>(null);
export const trackBusy = createStore(false);

const ERRORS = ["no_video", "outside", "too_small", "no_detail", "lost_at_once", "analysis_failed"];

/** Le clip vidéo choisi qui est à l'image à la tête de lecture, s'il y en a un seul. */
function trackedClip(sequence: Sequence | null, selected: readonly string[], now: number) {
  if (!sequence) return null;
  const clips = sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => selected.includes(c.id) && c.source.type === "media");
  const [clip] = clips;
  if (clips.length !== 1 || !clip) return null;
  return now >= clip.timeline_start && now < clip.timeline_start + clip.duration ? clip : null;
}

function nowFlicks(sequence: Sequence): number {
  return secondsToFlicks(snapToFrame(playheadStore.get().seconds, sequence.fps));
}

export function canTrackRegion(): boolean {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence || trackBusy.get()) return false;
  return trackedClip(sequence, selectionStore.get().clips, nowFlicks(sequence)) !== null;
}

/** Ouvre l'outil cadre du viewer sur le clip choisi. */
export function startTrackRegion(): void {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const clip = trackedClip(sequence, selectionStore.get().clips, nowFlicks(sequence));
  if (!clip) return;
  trackRegionStore.set(clip.id);
  notify("info", i18n.t("trackRegion.draw"));
}

/**
 * Le cadre tracé (pixels de séquence depuis le centre du cadre, `Drawn` de l'outil rectangle)
 * en fractions du cadre : centre et taille, ce que `plan_track` attend.
 */
export function regionOfDrawn(
  drawn: Pick<Drawn, "center" | "size">,
  sequence: Pick<Sequence, "width" | "height">,
): TrackRegion {
  return {
    x: drawn.center.x / sequence.width + 0.5,
    y: drawn.center.y / sequence.height + 0.5,
    w: drawn.size.x / sequence.width,
    h: drawn.size.y / sequence.height,
  };
}

/** Suit la zone tracée sur le clip `clip`, pose le nul et le choisit. */
export async function trackDrawn(clip: Clip["id"], drawn: Drawn): Promise<void> {
  trackRegionStore.set(null);
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence || trackBusy.get()) return;
  trackBusy.set(true);
  notify("info", i18n.t("trackRegion.analysing"));
  try {
    const plan = await commands.planTrack(
      clip,
      nowFlicks(sequence),
      regionOfDrawn(drawn, sequence),
      `trk-${newId()}`,
    );
    const ok = await run("history.trackRegion", plan.commands);
    if (!ok) return;
    selectClips([plan.null]);
    const time = (flicks: number) => formatTimecode(flicksToSeconds(flicks), sequence.fps);
    const ends = [
      plan.before !== "edge"
        ? tk(`trackRegion.before.${plan.before}`, { time: time(plan.start) })
        : "",
      plan.after !== "edge" ? tk(`trackRegion.after.${plan.after}`, { time: time(plan.end) }) : "",
    ].filter(Boolean);
    notify("ok", [i18n.t("trackRegion.done"), ...ends].join(" "));
  } catch (error) {
    if (typeof error === "string" && ERRORS.includes(error)) {
      notify("info", tk(`trackRegion.errors.${error}`));
    } else reportIpcError(error);
  } finally {
    trackBusy.set(false);
  }
}
