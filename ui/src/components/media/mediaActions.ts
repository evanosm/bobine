import { open } from "@tauri-apps/plugin-dialog";
import { commands, type Project } from "../../bindings";
import i18n from "../../i18n";
import { notify } from "../../lib/notifications";
import { run, translateMediaError } from "../../project/dispatch";
import { MEDIA_EXTENSIONS } from "../../project/importFiles";
import { projectStore } from "../../project/useProject";
import { baseName } from "../search/searchIndex";

/**
 * Actions du menu contextuel des médias (audit du 2026-11-24) : afficher le fichier dans le
 * Finder, relier un média hors ligne, retirer du projet. Rien de destructif : le fichier sur le
 * disque n'est jamais touché, et un média encore posé sur une timeline n'est pas retiré.
 */

/** Le média est-il lu par un clip d'une séquence ? PUR, testé. */
export function mediaInUse(project: Project | null, media: string): boolean {
  return (project?.sequences ?? []).some((sequence) =>
    sequence.tracks.some((track) =>
      track.clips.some((clip) => clip.source.type === "media" && clip.source.id === media),
    ),
  );
}

export async function revealMedia(media: string): Promise<void> {
  try {
    await commands.revealMedia(media);
  } catch {
    notify("error", i18n.t("media.revealFailed"));
  }
}

/** « Relier » : choisir le fichier retrouvé ; les clips gardent leur média. */
export async function relinkMedia(media: string): Promise<void> {
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: i18n.t("dialogs.mediaFiles"), extensions: MEDIA_EXTENSIONS }],
  });
  if (typeof picked !== "string") return;
  try {
    await commands.relinkMedia(media, picked);
    notify("ok", i18n.t("media.relinked", { name: baseName(picked) }));
  } catch (error) {
    notify("error", `${baseName(picked)} : ${translateMediaError(error)}`);
  }
}

/** Retire des médias du projet (annulable). Ceux qui sont encore posés sur une timeline restent. */
export function removeFromProject(ids: string[]): void {
  const project = projectStore.get().project;
  const free = ids.filter((id) => !mediaInUse(project, id));
  const kept = ids.length - free.length;
  if (kept > 0) notify("error", i18n.t("media.removeBlocked", { count: kept }));
  if (free.length === 0) return;
  void run(
    "history.removeMedia",
    free.map((media) => ({ type: "RemoveMedia" as const, media })),
  );
}
