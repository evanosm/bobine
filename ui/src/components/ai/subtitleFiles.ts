import { open, save } from "@tauri-apps/plugin-dialog";
import { commands, type SubtitleFormat } from "../../bindings";
import i18n from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { newId } from "../../lib/store";
import { run } from "../../project/dispatch";
import { activeSequence, projectStore } from "../../project/useProject";

/**
 * Sous-titres SRT et VTT (0.6.3) : le Rust lit le fichier et prépare la piste (`plan_subtitle_import`),
 * ici on la pose en UNE transaction annulable. L'export écrit la piste choisie dans un fichier.
 * Seule l'interface ouvre ces dialogues : Bob et le MCP ne lisent jamais un fichier.
 */

/** « Importer SRT/VTT » : choisir un fichier, poser une nouvelle piste de sous-titres tout en haut. */
export async function importSubtitles(): Promise<void> {
  try {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: i18n.t("captions.files.filter"), extensions: ["srt", "vtt"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    const id = `sub-${newId()}`;
    const plan = await commands.planSubtitleImport(picked, id, `${id}-c`, i18n.t("captions.track"));
    if (!plan.command) {
      notify("error", i18n.t("captions.files.none"));
      return;
    }
    const ok = await run("history.importSubtitles", [{ type: "AddCaptions", ...plan.command }]);
    if (!ok) return;
    notify(
      "ok",
      plan.skipped > 0
        ? i18n.t("captions.files.importedSkipped", { count: plan.count, skipped: plan.skipped })
        : i18n.t("captions.files.imported", { count: plan.count }),
    );
  } catch (error) {
    // Fichier illisible, trop gros ou d'un autre type : un message, pas le détail technique.
    if (typeof error === "string") notify("error", i18n.t("captions.files.unreadable"));
    else reportIpcError(error);
  }
}

/** « Exporter en SRT / VTT » : écrire la piste de sous-titres `track` dans le fichier choisi. */
export async function exportSubtitles(track: string, format: SubtitleFormat): Promise<void> {
  const sequence = activeSequence(projectStore.get().project);
  try {
    const path = await save({
      defaultPath: `${sequence?.name ?? i18n.t("captions.track")}.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    const count = await commands.exportSubtitles(track, format, path);
    notify("ok", i18n.t("captions.files.exported", { count }));
  } catch (error) {
    if (typeof error === "string") notify("error", i18n.t("captions.files.exportFailed"));
    else reportIpcError(error);
  }
}
