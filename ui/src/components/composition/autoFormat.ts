import type { Project } from "../../bindings";
import i18n from "../../i18n";
import { notify } from "../../lib/notifications";
import { mediaOf } from "../../project/clipSource";
import { formatRate, sizeLabel } from "../../project/compositions";
import { activeSequence, projectStore } from "../../project/useProject";
import { compositionDialogStore } from "./CompositionDialog";

/**
 * « Automatique » rendu visible (V1, knowledge/12) : quand le premier clip vidéo fixe le format
 * d'une séquence vide, un toast le dit, avec « Modifier ». Rien ne change jamais le format
 * dans le dos de l'utilisateur sans qu'il le voie.
 */
export type AutoFormat = { format: string; fps: string; file: string };

/** Ce que le toast annonce, ou `null`. PURE, testée. */
export function autoFormatChange(
  before: Project | null,
  after: Project | null,
  language: string,
): AutoFormat | null {
  const old = activeSequence(before);
  const next = activeSequence(after);
  if (!old || !next || old.id !== next.id || !old.auto_settings) return null;
  if (old.tracks.some((t) => t.clips.length > 0)) return null;
  for (const track of next.tracks) {
    if (track.kind !== "video") continue;
    const clip = track.clips[0];
    if (!clip) continue;
    const mediaId = mediaOf(clip);
    if (!mediaId) continue;
    const asset = after?.media.find((m) => m.id === mediaId);
    const file = asset ? (asset.path.split(/[\\/]/).pop() ?? asset.path) : mediaId;
    return {
      format: sizeLabel(next.width, next.height),
      fps: formatRate(next.fps, language),
      file,
    };
  }
  return null;
}

let started = false;

export function startAutoFormatWatch(): void {
  if (started) return;
  started = true;
  let previous = projectStore.get().project;
  projectStore.subscribe(() => {
    const current = projectStore.get().project;
    const change = autoFormatChange(previous, current, i18n.language);
    previous = current;
    if (!change) return;
    notify("info", i18n.t("composition.autoToast", change), {
      label: i18n.t("composition.modify"),
      run: () => compositionDialogStore.set(true),
    });
  });
}
