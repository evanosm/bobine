import { commands, type Project, type Rational } from "../../bindings";
import { createStore } from "../../lib/store";
import { middleFrame, projectDurationSeconds } from "../../project/compositions";
import { activeSequence } from "../../project/useProject";

/**
 * Projets récents et « Nouveautés » de l'écran d'accueil (V1). De l'état d'AFFICHAGE, dans
 * la config de l'app (`recents.json`), jamais dans un projet (knowledge/12).
 */
export type RecentProject = {
  path: string;
  /** Nom du fichier, sans le dossier ni l'extension. */
  name: string;
  /** Dernière ouverture ou sauvegarde (ISO 8601). */
  openedAt: string;
  durationSeconds: number;
  width: number;
  height: number;
  fps: Rational;
  /** Image du milieu de la séquence, en JPEG (data URL), ou `null`. */
  thumbnail: string | null;
};

export type RecentsFile = {
  version: 1;
  projects: RecentProject[];
  /** Version installée par la dernière mise à jour, et ses notes (« Nouveautés »). */
  whatsNew: { version: string; notes: string | null } | null;
};

export const MAX_RECENTS = 12;

export function emptyRecents(): RecentsFile {
  return { version: 1, projects: [], whatsNew: null };
}

export const recentsStore = createStore<RecentsFile>(emptyRecents());

function isRecent(value: unknown): value is RecentProject {
  if (typeof value !== "object" || value === null) return false;
  const r = value as Record<string, unknown>;
  return (
    typeof r.path === "string" &&
    typeof r.name === "string" &&
    typeof r.openedAt === "string" &&
    typeof r.width === "number" &&
    typeof r.height === "number"
  );
}

/** Lit un fichier `recents.json` ; un fichier abîmé donne une liste vide, jamais un crash. */
export function parseRecents(text: string | null): RecentsFile {
  if (!text) return emptyRecents();
  try {
    const raw = JSON.parse(text) as Partial<RecentsFile>;
    const projects = Array.isArray(raw.projects) ? raw.projects.filter(isRecent) : [];
    const whatsNew = raw.whatsNew && typeof raw.whatsNew.version === "string" ? raw.whatsNew : null;
    return { version: 1, projects: projects.slice(0, MAX_RECENTS), whatsNew };
  } catch {
    return emptyRecents();
  }
}

/** Le projet en tête de liste (sans doublon), la liste bornée. PURE, testée. */
export function withRecent(file: RecentsFile, entry: RecentProject): RecentsFile {
  const others = file.projects.filter((p) => !samePath(p.path, entry.path));
  return { ...file, projects: [entry, ...others].slice(0, MAX_RECENTS) };
}

export function withoutRecent(file: RecentsFile, path: string): RecentsFile {
  return { ...file, projects: file.projects.filter((p) => !samePath(p.path, path)) };
}

/** Windows ne distingue pas les majuscules dans les chemins. */
function samePath(a: string, b: string): boolean {
  return a.replaceAll("\\", "/").toLowerCase() === b.replaceAll("\\", "/").toLowerCase();
}

export function projectName(path: string): string {
  const file = path.split(/[\\/]/).pop() ?? path;
  return file.replace(/\.(bobine|json)$/i, "");
}

let loaded = false;

export async function loadRecents(): Promise<void> {
  try {
    recentsStore.set(parseRecents(await commands.readUiConfig("recents")));
  } catch {
    recentsStore.set(emptyRecents());
  }
  loaded = true;
}

async function save(file: RecentsFile): Promise<void> {
  recentsStore.set(file);
  try {
    await commands.writeUiConfig("recents", JSON.stringify(file));
  } catch {
    // pas grave : la liste ne sera simplement pas mémorisée
  }
}

async function ready(): Promise<RecentsFile> {
  if (!loaded) await loadRecents();
  return recentsStore.get();
}

/** Après une ouverture ou une sauvegarde : le projet passe en tête, avec sa vignette. */
export async function rememberProject(path: string, project: Project): Promise<void> {
  const sequence = activeSequence(project);
  const entry: RecentProject = {
    path,
    name: projectName(path),
    openedAt: new Date().toISOString(),
    durationSeconds: projectDurationSeconds(project),
    width: sequence?.width ?? 0,
    height: sequence?.height ?? 0,
    fps: sequence?.fps ?? { num: 30, den: 1 },
    thumbnail: await projectThumbnail(project),
  };
  await save(withRecent(await ready(), entry));
}

export async function forgetProject(path: string): Promise<void> {
  await save(withoutRecent(await ready(), path));
}

/** Mise à jour sur le point d'être installée : ses notes seront montrées au prochain accueil. */
export async function rememberUpdate(version: string, notes: string | null): Promise<void> {
  await save({ ...(await ready()), whatsNew: { version, notes } });
}

export async function dismissWhatsNew(): Promise<void> {
  await save({ ...(await ready()), whatsNew: null });
}

/** Vignette 16:9 de 240 px de large, en JPEG : quelques Ko dans `recents.json`. */
async function projectThumbnail(project: Project): Promise<string | null> {
  const frame = middleFrame(project);
  if (!frame) return null;
  try {
    const thumb = await commands.getThumbnail(frame.media, frame.time, 135);
    if (!thumb) return null;
    const binary = atob(thumb.rgba_base64);
    const bytes = new Uint8ClampedArray(new ArrayBuffer(binary.length));
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    const source = document.createElement("canvas");
    source.width = thumb.width;
    source.height = thumb.height;
    source.getContext("2d")?.putImageData(new ImageData(bytes, thumb.width, thumb.height), 0, 0);
    const canvas = document.createElement("canvas");
    canvas.width = 240;
    canvas.height = 135;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    const scale = Math.min(canvas.width / thumb.width, canvas.height / thumb.height);
    const w = thumb.width * scale;
    const h = thumb.height * scale;
    ctx.drawImage(source, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
    return canvas.toDataURL("image/jpeg", 0.75);
  } catch {
    return null;
  }
}
