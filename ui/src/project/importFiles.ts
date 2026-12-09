import { open } from "@tauri-apps/plugin-dialog";
import { commands, type ImportReport, type MediaScan } from "../bindings";
import { FONT_EXTENSIONS, importFonts } from "../components/text/textActions";
import i18n from "../i18n";
import { dismiss, notify } from "../lib/notifications";
import { track } from "../lib/track";
import { translateMediaError } from "./dispatch";

export const MEDIA_EXTENSIONS = [
  "mp4",
  "mov",
  "m4v",
  "mkv",
  "webm",
  // Caméscopes (AVCHD), TNT, DVD, broadcast et anciens formats : décodés par FFmpeg (LGPL).
  "mts",
  "m2ts",
  "ts",
  "mpg",
  "mpeg",
  "m2v",
  "vob",
  "mxf",
  "dv",
  "avi",
  "wmv",
  "asf",
  "flv",
  "3gp",
  "3g2",
  "ogv",
  "wav",
  "mp3",
  "m4a",
  "aac",
  "flac",
  "aif",
  "aiff",
  "caf",
  "ogg",
  "oga",
  "opus",
  "wma",
  "ac3",
  "eac3",
  "png",
  "jpg",
  "jpeg",
  "bmp",
  "tif",
  "tiff",
  "webp",
  // Images vectorielles (0.6-D) : dessinées nettes à toute taille, décomposables en calques.
  "svg",
  "svgz",
  // Compositions HyperFrames (0.9) : une page `.html` choisie à la main (jamais dans un dossier importé).
  "html",
  "htm",
];

/** Au-delà, la recherche des médias d'un dossier se signale par un message (pas de spinner). */
const SLOW_SCAN_MS = 300;
/** Au-delà, les fichiers refusés sont résumés en un seul message. */
const MAX_FAILURE_NOTICES = 3;

/** Dossiers (0.3) : remplacés par leurs médias, sous-dossiers compris (parcours côté Rust). */
async function expandFolders(paths: string[]): Promise<MediaScan> {
  const progress: { id: string | null } = { id: null };
  const timer = setTimeout(() => {
    progress.id = notify("info", i18n.t("media.folder.scanning"));
  }, SLOW_SCAN_MS);
  try {
    return await commands.expandMediaPaths(paths);
  } catch {
    return { files: paths, ignored: 0, incomplete: false, folders: 0 };
  } finally {
    clearTimeout(timer);
    if (progress.id) dismiss(progress.id);
  }
}

/** Bilan d'un import : importés, déjà là, laissés de côté. */
function importSummary(scan: MediaScan, report: ImportReport): string {
  const parts = [i18n.t("media.folder.imported", { count: report.imported.length })];
  if (report.existing.length > 0) {
    parts.push(i18n.t("media.folder.existing", { count: report.existing.length }));
  }
  if (scan.ignored > 0) parts.push(i18n.t("media.folder.ignored", { count: scan.ignored }));
  if (scan.incomplete) parts.push(i18n.t("media.folder.incomplete"));
  return parts.join(" ");
}

/**
 * Importe des fichiers ou des dossiers (sans les placer) : une seule étape d'annulation. Un
 * fichier déjà dans le projet n'est pas réimporté. Renvoie TOUS les médias concernés (nouveaux
 * et déjà là) dans l'ordre reçu : l'ordre où ils se posent sur la timeline.
 */
export async function importPaths(
  paths: string[],
  /** `byRecording` : dans l'ordre du tournage (date de prise de vue), pas l'ordre reçu (US-2.2). */
  options: { announce?: boolean; byRecording?: boolean } = {},
): Promise<string[]> {
  const scan = await expandFolders(paths);
  // Polices (V3) : rendues utilisables par les textes du projet, pas importées comme médias.
  const isFont = (p: string) => FONT_EXTENSIONS.includes(p.split(".").pop()?.toLowerCase() ?? "");
  const fonts = scan.files.filter(isFont);
  if (fonts.length > 0) await importFonts(fonts);
  const found = scan.files.filter((p) => !isFont(p));
  const media = options.byRecording ? await commands.sortByRecording(found) : found;
  if (media.length === 0) {
    if (scan.folders > 0) notify("info", i18n.t("media.folder.empty"));
    return [];
  }
  const progress =
    scan.folders > 0
      ? notify("info", i18n.t("media.folder.importing", { count: media.length }))
      : null;
  try {
    const report = await commands.importFiles(
      media,
      i18n.t("history.import", { count: media.length }),
    );
    if (progress) dismiss(progress);
    if (report.failed.length > MAX_FAILURE_NOTICES) {
      notify("error", i18n.t("media.folder.failed", { count: report.failed.length }));
    } else {
      for (const failure of report.failed) {
        const name = failure.path.split(/[\\/]/).pop() ?? failure.path;
        notify("error", `${name} : ${translateMediaError(failure.error)}`);
      }
    }
    // Le bilan : toujours pour un dossier, sur demande pour des fichiers (panneau Fichiers).
    const announce = scan.folders > 0 || options.announce === true;
    if (announce && report.ordered.length > 0) notify("ok", importSummary(scan, report));
    if (report.imported.length > 0) track("media_imported", { count: report.imported.length });
    return report.ordered;
  } catch {
    if (progress) dismiss(progress);
    notify("error", i18n.t("errors.unknown"));
    return [];
  }
}

/** « Importer un dossier… » : choisir un ou plusieurs dossiers, importés avec leurs sous-dossiers. */
export async function importFolderWithDialog(): Promise<string[]> {
  const picked = await open({ multiple: true, directory: true });
  if (!picked) return [];
  return importPaths(Array.isArray(picked) ? picked : [picked]);
}

/** Ctrl/Cmd+I : choisir des fichiers puis les importer. */
export async function importWithDialog(): Promise<string[]> {
  const picked = await open({
    multiple: true,
    directory: false,
    filters: [{ name: i18n.t("dialogs.mediaFiles"), extensions: MEDIA_EXTENSIONS }],
  });
  if (!picked) return [];
  return importPaths(Array.isArray(picked) ? picked : [picked]);
}

/** Choisir des fichiers sans les importer (zone de dépôt de l'accueil : « Choisir des fichiers »). */
export async function pickMediaPaths(): Promise<string[]> {
  const picked = await open({
    multiple: true,
    directory: false,
    filters: [{ name: i18n.t("dialogs.mediaFiles"), extensions: MEDIA_EXTENSIONS }],
  });
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}

/** Montage du réalisateur HyperFrames (0.9) : choisir un `montage.json`, posé en une étape d'annulation. */
export async function importMontageWithDialog(): Promise<void> {
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: i18n.t("dialogs.montageFile"), extensions: ["json"] }],
  });
  if (typeof picked !== "string") return;
  try {
    await commands.importHfMontage(picked);
  } catch (e) {
    notify("error", i18n.t("dialogs.montageFailed", { reason: String(e) }));
  }
}
