import type { CloudUpdate, Command_Deserialize, CopiedKeyframe, Permission } from "../bindings";
import type { NullRequest } from "../project/parenting";

/**
 * Protocole entre un plugin (dans son iframe isolée, `bobine-ext://`) et Bobine (lot P2,
 * `docs/plugins/plan-v1.md`). Le plugin n'a ni Tauri, ni réseau, ni DOM de l'app : il envoie des
 * messages `call` et reçoit des `result` et des `event`. Tout ce qui suit est PUR (testé) ; le
 * branchement aux iframes est dans `pluginHost.ts`.
 *
 * Message reçu d'un plugin : `{ bobine: 1, kind: "call", id, method, params }`.
 * Réponse : `{ bobine: 1, kind: "result", id, ok, value | error }`.
 * Événement poussé : `{ bobine: 1, kind: "event", name, data }` (`command`, `selection`, `project`,
 * `settings`, `theme`, `message`, `progress`, `panel`, `resources`, `cloud.progress`, `cloud.done`,
 * `cloud.failed`).
 */
export const PROTOCOL = 1;

export type PluginCall = { bobine: 1; kind: "call"; id: number; method: string; params: unknown };

export type PluginReply =
  | { bobine: 1; kind: "result"; id: number; ok: true; value: unknown }
  | {
      bobine: 1;
      kind: "result";
      id: number;
      ok: false;
      error: { code: string; message: string; data?: Record<string, unknown> };
    };

export type PluginEvent = { bobine: 1; kind: "event"; name: string; data: unknown };

/** Méthodes ouvertes aux plugins, et les permissions que chacune demande, TOUTES accordées. */
const ENCODE = ["media_frames", "project_write"] as const;
export const METHODS = {
  "project.get": ["project_read"],
  "selection.get": ["project_read"],
  "project.propose": ["project_write"],
  "project.dispatch": ["project_write"],
  // 0.5-H (Trackine) : un objet nul animé et ses enfants, proposés comme `project.propose`.
  "project.null.create": ["project_write"],
  "ui.notify": [],
  // 0.6.5 : ouvrir ou fermer un panneau DU plugin (bibliothèque, ou la scène pour `where: "stage"`).
  "ui.panel.open": [],
  "ui.panel.close": [],
  // 0.6.6 : Ctrl/Cmd+Z d'un panneau, relayé à l'historique de Bobine (panneaux seulement, `pluginHost`).
  "history.undo": ["project_write"],
  "history.redo": ["project_write"],
  "settings.get": [],
  "theme.get": [],
  "native.call": ["native_worker"],
  // Annuler : tue le programme natif du plugin (appel en cours en `stopped`, rendu ouvert annulé).
  "native.stop": ["native_worker"],
  "media.frames": ["media_frames"],
  // Vignette d'un média (celles de l'app) pour le panneau d'un plugin.
  "media.thumbnail": ["media_frames"],
  // Message d'une iframe du plugin à ses autres iframes (panneau ↔ logique) : rien ne sort du plugin.
  "plugin.post": [],
  // Lot P5 (Scaline) : l'app encode les images du worker puis importe le fichier.
  "media.encode.begin": ENCODE,
  "media.encode.append": ENCODE,
  "media.encode.finish": ENCODE,
  "media.encode.cancel": ENCODE,
  // 0.6.6-R : ressources déclarées dans le manifeste (signé), téléchargées par Bobine avec
  // l'accord de l'utilisateur. Pas de permission : Rust refuse un plugin qui n'en déclare pas.
  "resources.status": [],
  "resources.fetch": [],
  "resources.remove": [],
  // Rendu cloud payé en crédits (`docs/plugins/cloud-gpu.md` §5.1) : Bobine garde le jeton du
  // compte, recopie la plage du clip, l'envoie, suit la tâche et importe le résultat.
  "cloud.render.estimate": ["cloud_render"],
  "cloud.render.start": ["cloud_render"],
  "cloud.render.cancel": ["cloud_render"],
} as const satisfies Record<string, readonly Permission["type"][]>;

export type Method = keyof typeof METHODS;

/** Commandes qu'aucun plugin ne peut envoyer : comme Bob, il n'importe ni fichier ni police. */
export const FORBIDDEN_COMMANDS = [
  "ImportMedia",
  "SetMediaInfo",
  "ImportFonts",
  // Chemins de fichiers locaux : seulement depuis une boîte de dialogue de l'app (audit du 2026-11-29).
  "RelinkMedia",
  "SetEffectLut",
] as const;

/** Plafonds : un plugin qui boucle ne noie ni l'historique ni l'interface. */
export const MAX_CALLS_PER_SECOND = 40;
export const MAX_COMMANDS = 500;
export const MAX_TEXT = 200;

export class CallError extends Error {
  constructor(
    readonly code: string,
    message: string,
    /** Détails propres au code, rendus au plugin dans `error.data` (`retry_after`…). */
    readonly data: Record<string, unknown> = {},
  ) {
    super(message);
  }
}

/** Le message est-il un appel bien formé ? (un plugin peut envoyer n'importe quoi) */
export function asCall(data: unknown): PluginCall | null {
  if (typeof data !== "object" || data === null) return null;
  const m = data as Record<string, unknown>;
  if (m.bobine !== PROTOCOL || m.kind !== "call") return null;
  if (typeof m.id !== "number" || !Number.isInteger(m.id) || typeof m.method !== "string")
    return null;
  return { bobine: 1, kind: "call", id: m.id, method: m.method, params: m.params };
}

/** Vérifie que la méthode existe et que le plugin a TOUTES les permissions qu'elle demande. */
export function checkPermission(method: string, granted: Permission[]): Method {
  if (!Object.hasOwn(METHODS, method)) {
    throw new CallError("unknown_method", `unknown method ${method}`);
  }
  const needed: readonly Permission["type"][] = METHODS[method as Method];
  const missing = needed.filter((type) => !granted.some((p) => p.type === type));
  if (missing.length > 0) {
    throw new CallError(
      "permission_denied",
      `${method} needs the ${missing.join(" and ")} permission${missing.length > 1 ? "s" : ""}`,
    );
  }
  return method as Method;
}

/** Transaction demandée par un plugin : libellé court, commandes connues et permises. */
export function checkTransaction(params: unknown): {
  label: string;
  commands: Command_Deserialize[];
} {
  if (typeof params !== "object" || params === null) {
    throw new CallError("invalid_params", "expected { label, commands }");
  }
  const p = params as Record<string, unknown>;
  const label = typeof p.label === "string" ? p.label.trim().slice(0, MAX_TEXT) : "";
  if (!label) throw new CallError("invalid_params", "a non-empty label is required");
  if (!Array.isArray(p.commands) || p.commands.length === 0) {
    throw new CallError("invalid_params", "commands must be a non-empty array");
  }
  if (p.commands.length > MAX_COMMANDS) {
    throw new CallError("invalid_params", `at most ${MAX_COMMANDS} commands`);
  }
  for (const command of p.commands) {
    const type =
      typeof command === "object" && command !== null
        ? (command as Record<string, unknown>).type
        : undefined;
    if (typeof type !== "string")
      throw new CallError("invalid_params", "every command needs a type");
    if ((FORBIDDEN_COMMANDS as readonly string[]).includes(type)) {
      throw new CallError("forbidden_command", `${type} is not available to plugins`);
    }
  }
  // La Command API de Rust valide chaque commande en détail (dry-run) : un refus revient au plugin.
  return { label, commands: p.commands as Command_Deserialize[] };
}

/** Clips liés à un nul par un seul appel : autant qu'un plafond de commandes. */
export const MAX_NULL_CHILDREN = MAX_COMMANDS;

/**
 * `project.null.create` (0.5-H, Trackine) : `{ label, at, duration?, keys?, children?, parentAt? }`.
 * Temps en flicks comme les commandes ; `keys` = `CopiedKeyframe` relatifs au début du nul (comme
 * `PasteKeyframes`) ; `children` = clips à lier, qui gardent leur image à `parentAt` (début de
 * chaque clip par défaut). Rust valide chaque commande en détail.
 */
export function checkNullCreate(params: unknown): { label: string } & NullRequest {
  if (typeof params !== "object" || params === null) {
    throw new CallError("invalid_params", "expected { label, at, keys, children }");
  }
  const p = params as Record<string, unknown>;
  const label = typeof p.label === "string" ? p.label.trim().slice(0, MAX_TEXT) : "";
  if (!label) throw new CallError("invalid_params", "a non-empty label is required");
  const flicks = (v: unknown, name: string, positive: boolean): number | null => {
    if (v === undefined || v === null) return null;
    if (typeof v !== "number" || !Number.isSafeInteger(v) || v < (positive ? 1 : 0)) {
      throw new CallError("invalid_params", `${name} must be a whole number of flicks`);
    }
    return v;
  };
  const at = flicks(p.at, "at", false);
  if (at === null) throw new CallError("invalid_params", "at is required (flicks)");
  const keys = p.keys ?? [];
  if (!Array.isArray(keys) || keys.length > MAX_COMMANDS * 20) {
    throw new CallError("invalid_params", `keys: an array of at most ${MAX_COMMANDS * 20}`);
  }
  const children = p.children ?? [];
  if (
    !Array.isArray(children) ||
    children.length > MAX_NULL_CHILDREN ||
    !children.every((c) => typeof c === "string" && c.length > 0 && c.length <= 200)
  ) {
    throw new CallError("invalid_params", "children: an array of clip ids");
  }
  return {
    label,
    at,
    duration: flicks(p.duration, "duration", true),
    keys: keys as CopiedKeyframe[],
    children: children as string[],
    parentAt: flicks(p.parentAt, "parentAt", false),
  };
}

/** Notification demandée par un plugin : un type connu, un texte court. */
export function checkNotify(params: unknown): { kind: "info" | "ok" | "error"; text: string } {
  const p = (typeof params === "object" && params !== null ? params : {}) as Record<
    string,
    unknown
  >;
  const kind = p.kind === "ok" || p.kind === "error" ? p.kind : "info";
  const text = typeof p.text === "string" ? p.text.trim().slice(0, MAX_TEXT) : "";
  if (!text) throw new CallError("invalid_params", "a non-empty text is required");
  return { kind, text };
}

/** Compteur d'appels par seconde, un par plugin. */
export function rateLimiter(max = MAX_CALLS_PER_SECOND, now: () => number = Date.now) {
  let windowStart = 0;
  let count = 0;
  return (): boolean => {
    const t = now();
    if (t - windowStart >= 1000) {
      windowStart = t;
      count = 0;
    }
    count += 1;
    return count <= max;
  };
}

export function reply(id: number, value: unknown): PluginReply {
  return { bobine: 1, kind: "result", id, ok: true, value };
}

export function failure(id: number, error: unknown): PluginReply {
  const code = error instanceof CallError ? error.code : "failed";
  const message = error instanceof Error ? error.message : String(error);
  const data = error instanceof CallError && Object.keys(error.data).length > 0 ? error.data : null;
  return {
    bobine: 1,
    kind: "result",
    id,
    ok: false,
    error: data ? { code, message, data } : { code, message },
  };
}

export function event(name: string, data: unknown): PluginEvent {
  return { bobine: 1, kind: "event", name, data };
}

/** Id d'action d'une commande de plugin (palette, menus) : `plugin.<extension>.<commande>`. */
export function actionId(extension: string, command: string): string {
  return `plugin.${extension}.${command}`;
}

/** Délai d'un appel natif : 60 s par défaut, 10 min au plus (l'app borne aussi). */
export const NATIVE_DEFAULT_TIMEOUT_S = 60;
export const NATIVE_MAX_TIMEOUT_S = 600;
/** Paramètres d'un appel natif, en JSON : 1 Mo au plus. */
export const NATIVE_MAX_PARAMS = 1024 * 1024;

/** `native.call` : `{ method, params?, timeout? }` (méthode du worker, délai en secondes). */
export function checkNativeCall(params: unknown): {
  method: string;
  params: string;
  timeout: number;
} {
  const p = (typeof params === "object" && params !== null ? params : {}) as Record<
    string,
    unknown
  >;
  const method = typeof p.method === "string" ? p.method : "";
  if (!/^[A-Za-z0-9_.-]{1,64}$/.test(method)) {
    throw new CallError("invalid_params", "method: letters, digits, _ . - (64 at most)");
  }
  const json = JSON.stringify(p.params ?? null);
  if (json.length > NATIVE_MAX_PARAMS) throw new CallError("invalid_params", "params are too big");
  const asked = typeof p.timeout === "number" && Number.isFinite(p.timeout) ? p.timeout : null;
  const timeout = Math.round(
    Math.min(Math.max(asked ?? NATIVE_DEFAULT_TIMEOUT_S, 1), NATIVE_MAX_TIMEOUT_S),
  );
  return { method, params: json, timeout };
}

/** Images demandées par `media.frames` (l'app les décode, son worker natif les lit). */
export type FramesParams = {
  media: string | null;
  clip: string | null;
  from: number | null;
  to: number | null;
  width: number;
  height: number;
  format: "gray" | "rgba";
  fps: number | null;
  /** Chaque image du média dans `[from, to)`, `fps` ignoré (avec `media` seulement). */
  every_frame: boolean;
};

export const FRAMES_MAX_SIDE = 1920;
export const FRAMES_MAX_FPS = 30;

/** `media.frames` : un média OU un clip, une taille bornée, un format connu. */
export function checkFrames(params: unknown): FramesParams {
  const p = (typeof params === "object" && params !== null ? params : {}) as Record<
    string,
    unknown
  >;
  const id = (v: unknown) => (typeof v === "string" && v.length > 0 && v.length <= 200 ? v : null);
  const media = id(p.media);
  const clip = id(p.clip);
  if ((media === null) === (clip === null)) {
    throw new CallError("invalid_params", "give either media or clip");
  }
  const time = (v: unknown, name: string): number | null => {
    if (v === undefined || v === null) return null;
    if (typeof v !== "number" || !Number.isFinite(v) || v < 0) {
      throw new CallError("invalid_params", `${name} must be a positive number of seconds`);
    }
    return v;
  };
  const side = (v: unknown, name: string): number => {
    if (typeof v !== "number" || !Number.isInteger(v) || v < 1) {
      throw new CallError("invalid_params", `${name} must be a positive integer`);
    }
    return Math.min(v, FRAMES_MAX_SIDE);
  };
  if (p.format !== "gray" && p.format !== "rgba") {
    throw new CallError("invalid_params", 'format is "gray" or "rgba"');
  }
  if (p.every_frame !== undefined && typeof p.every_frame !== "boolean") {
    throw new CallError("invalid_params", "every_frame is true or false");
  }
  const everyFrame = p.every_frame === true;
  if (everyFrame && media === null) {
    throw new CallError("invalid_params", "every_frame works with media, not clip");
  }
  let fps: number | null = null;
  if (!everyFrame && p.fps !== undefined && p.fps !== null) {
    if (typeof p.fps !== "number" || !Number.isInteger(p.fps) || p.fps < 1) {
      throw new CallError("invalid_params", "fps must be a positive integer");
    }
    fps = Math.min(p.fps, FRAMES_MAX_FPS);
  }
  return {
    media,
    clip,
    from: time(p.from, "from"),
    to: time(p.to, "to"),
    width: side(p.width, "width"),
    height: side(p.height, "height"),
    format: p.format,
    fps,
    every_frame: everyFrame,
  };
}

/** Bornes d'un rendu (`media.encode.begin`), les mêmes que l'app (`plugin_encode.rs`). */
export const ENCODE_MAX_SIDE = 8192;
export const ENCODE_MAX_AREA = 8192 * 4320;
export const ENCODE_MAX_FPS = 240;

export type EncodeBeginParams = {
  width: number;
  height: number;
  fps: { num: number; den: number };
  name: string;
  frames: number | null;
};

/** `media.encode.begin` : côtés pairs, ≤ 8192, aire ≤ 8192 × 4320, cadence ≤ 240, un nom. */
export function checkEncodeBegin(params: unknown): EncodeBeginParams {
  const p = record(params);
  const side = (v: unknown, name: string): number => {
    if (typeof v !== "number" || !Number.isInteger(v) || v < 2 || v > ENCODE_MAX_SIDE || v % 2) {
      throw new CallError("invalid_params", `${name} must be even, between 2 and 8192`);
    }
    return v;
  };
  const width = side(p.width, "width");
  const height = side(p.height, "height");
  if (width * height > ENCODE_MAX_AREA) {
    throw new CallError("invalid_params", "at most 8192 x 4320 pixels");
  }
  const fps = record(p.fps);
  const whole = (v: unknown) =>
    typeof v === "number" && Number.isInteger(v) && v >= 1 && v <= 0xffff_ffff;
  if (!whole(fps.num) || !whole(fps.den)) {
    throw new CallError("invalid_params", "fps is { num, den }, two positive integers");
  }
  const num = fps.num as number;
  const den = fps.den as number;
  if (num > ENCODE_MAX_FPS * den) {
    throw new CallError("invalid_params", `fps must be ${ENCODE_MAX_FPS} at most`);
  }
  const name = typeof p.name === "string" ? p.name.trim().slice(0, MAX_TEXT) : "";
  if (!name) throw new CallError("invalid_params", "a non-empty name is required");
  // Facultatif : nombre d'images prévu, pour refuser d'emblée un rendu sans place (`disk_full`).
  const frames = p.frames ?? null;
  if (
    frames !== null &&
    (typeof frames !== "number" || !Number.isInteger(frames) || frames < 1 || frames > 0xffff_ffff)
  ) {
    throw new CallError("invalid_params", "frames is a positive integer");
  }
  return { width, height, fps: { num, den }, name, frames };
}

/** `media.encode.append` / `finish` / `cancel` : la session, et le fichier brut pour `append`. */
export function checkEncodeSession(params: unknown): { session: string } {
  const p = record(params);
  if (typeof p.session !== "string" || !/^[A-Za-z0-9]{1,64}$/.test(p.session)) {
    throw new CallError("invalid_params", "session is the value returned by media.encode.begin");
  }
  return { session: p.session };
}

export function checkEncodeAppend(params: unknown): { session: string; raw: string } {
  const { session } = checkEncodeSession(params);
  const raw = record(params).raw;
  // Chemin relatif au dossier de travail ; l'app le revérifie (ni `..`, ni lien, ni absolu).
  if (typeof raw !== "string" || raw.length === 0 || raw.length > 200) {
    throw new CallError("invalid_params", "raw is a path relative to the work folder");
  }
  return { session, raw };
}

/** `media.thumbnail` : hauteur de l'image (0.6.5 : image exacte jusqu'à 1440 px, `PLUGIN_FRAME_MAX_HEIGHT` côté Rust). */
export const THUMBNAIL_MIN_HEIGHT = 16;
export const THUMBNAIL_MAX_HEIGHT = 1440;

/** `media.thumbnail` : un média, un instant du média (secondes), une hauteur bornée. */
export function checkThumbnail(params: unknown): { media: string; time: number; height: number } {
  const p = record(params);
  if (typeof p.media !== "string" || p.media.length === 0 || p.media.length > 200) {
    throw new CallError("invalid_params", "media is the id of a media of the project");
  }
  if (typeof p.time !== "number" || !Number.isFinite(p.time) || p.time < 0) {
    throw new CallError("invalid_params", "time must be a positive number of seconds");
  }
  if (typeof p.height !== "number" || !Number.isInteger(p.height) || p.height < 1) {
    throw new CallError("invalid_params", "height must be a positive integer");
  }
  const height = Math.min(Math.max(p.height, THUMBNAIL_MIN_HEIGHT), THUMBNAIL_MAX_HEIGHT);
  return { media: p.media, time: p.time, height };
}

/** `plugin.post` : message d'une iframe d'un plugin à ses autres iframes (JSON, 64 Ko au plus). */
export const MAX_POST_BYTES = 64 * 1024;

export function checkPost(params: unknown): unknown {
  let text: string | undefined;
  try {
    text = JSON.stringify(params);
  } catch {
    text = undefined;
  }
  if (text === undefined || text.length > MAX_POST_BYTES) {
    throw new CallError("invalid_params", "the message must be JSON, 64 KB at most");
  }
  return JSON.parse(text) as unknown;
}

function record(value: unknown): Record<string, unknown> {
  return (typeof value === "object" && value !== null ? value : {}) as Record<string, unknown>;
}

/**
 * Erreur renvoyée par une commande de l'app (`{ code, message }`, comme `NativeError`) : le plugin
 * reçoit le même code. Toute autre forme devient `failed`.
 */
export function asCallError(error: unknown): CallError {
  if (typeof error === "object" && error !== null) {
    const e = error as Record<string, unknown>;
    if (typeof e.code === "string" && /^[a-z0-9_]{1,40}$/.test(e.code)) {
      const data =
        typeof e.retry_after === "number" && Number.isFinite(e.retry_after)
          ? { retry_after: e.retry_after }
          : {};
      return new CallError(
        e.code,
        typeof e.message === "string" ? e.message.slice(0, 500) : "",
        data,
      );
    }
  }
  return new CallError("failed", error instanceof Error ? error.message : String(error));
}

/** Opérations du rendu cloud (§5.1) ; leurs `params` sont validés par Rust puis par le serveur. */
export const CLOUD_OPS = ["scaline.upscale", "scaline.interpolate", "smoothine.blur"] as const;
/** Paramètres d'un rendu cloud, en JSON : 64 Ko au plus (l'app borne aussi). */
export const CLOUD_MAX_PARAMS = 64 * 1024;

/** `cloud.render.estimate` / `start` : `{ clip, op, params }`, `params` transmis en JSON. */
export function checkCloudRender(params: unknown): { clip: string; op: string; params: string } {
  const p = record(params);
  if (typeof p.clip !== "string" || p.clip.length === 0 || p.clip.length > 200) {
    throw new CallError("invalid_params", "clip is the id of a clip of the project");
  }
  if (typeof p.op !== "string" || !(CLOUD_OPS as readonly string[]).includes(p.op)) {
    throw new CallError("unknown_op", `op is one of ${CLOUD_OPS.join(", ")}`);
  }
  if (typeof p.params !== "object" || p.params === null || Array.isArray(p.params)) {
    throw new CallError("invalid_params", "params is an object");
  }
  const json = JSON.stringify(p.params);
  if (json.length > CLOUD_MAX_PARAMS) throw new CallError("invalid_params", "params are too big");
  return { clip: p.clip, op: p.op, params: json };
}

/** `cloud.render.cancel` : `{ job }`, l'id rendu par `cloud.render.start`. */
export function checkCloudJob(params: unknown): { job: string } {
  const job = record(params).job;
  if (typeof job !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(job)) {
    throw new CallError("invalid_params", "job is the value returned by cloud.render.start");
  }
  return { job };
}

/** Nouvelle d'une tâche cloud (événement de l'app) → événement du plugin (`cloud.progress`…). */
export function cloudEvent(update: CloudUpdate): PluginEvent {
  switch (update.type) {
    case "progress":
      return event("cloud.progress", {
        job: update.job,
        phase: update.phase,
        progress: update.progress ?? 0,
        eta_s: update.eta_s ?? null,
        // Phase `queued` : entrée dans la file (ISO 8601), pour dire depuis quand on attend.
        ...(update.queued_since ? { queued_since: update.queued_since } : {}),
      });
    case "done":
      return event("cloud.done", {
        job: update.job,
        media: update.media,
        source_in: update.source_in,
        credits: update.credits,
      });
    case "failed":
      return event("cloud.failed", {
        job: update.job,
        code: update.code,
        message: update.message,
        refunded: update.refunded,
      });
  }
}

/** Avancement global d'une tâche cloud pour la barre du haut (le calcul pèse le plus). */
const CLOUD_PHASES = {
  upload: [0, 0.15],
  queued: [0.15, 0.2],
  render: [0.2, 0.9],
  download: [0.9, 0.99],
  import: [0.99, 1],
} as const;

export function cloudOverall(phase: keyof typeof CLOUD_PHASES, progress: number): number {
  const [from, to] = CLOUD_PHASES[phase];
  const p = Number.isFinite(progress) ? Math.min(Math.max(progress, 0), 1) : 0;
  return from + (to - from) * p;
}
