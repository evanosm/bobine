import { createStore, newId } from "./store";

/** Message éphémère en bas de l'écran (erreur d'une commande, import terminé…). */
export type Notice = {
  id: string;
  kind: "error" | "info" | "ok";
  text: string;
  /** Lien d'action dans le message (« Modifier », V1). */
  action?: { label: string; run: () => void } | undefined;
  /** Seconde action, après la première (« Partager » d'un export terminé). */
  more?: { label: string; run: () => void } | undefined;
};

export const noticesStore = createStore<Notice[]>([]);

const LIFETIME_MS = 5000;
/** Un message avec une action, ou une erreur, reste plus longtemps : le temps de lire. */
const LONG_LIFETIME_MS = 10000;
/** Temps minimal laissé après le départ de la souris ou du focus. */
const RESUME_MIN_MS = 2000;

/** Minuteur d'un message : en pause (survol, focus), il garde le temps qui lui restait. */
type Timer = { handle: ReturnType<typeof setTimeout> | null; remaining: number; started: number };
const timers = new Map<string, Timer>();

function start(id: string, ms: number): void {
  timers.set(id, { handle: setTimeout(() => dismiss(id), ms), remaining: ms, started: Date.now() });
}

/** Les derniers messages affichés, gardés pour la session : une erreur disparue se retrouve (R-15). */
export type LoggedNotice = { id: string; kind: Notice["kind"]; text: string; at: number };

export const noticeLogStore = createStore<LoggedNotice[]>([]);
export const NOTICE_LOG_SIZE = 20;

/**
 * Messages en attente : un seul est affiché à la fois (audit du 2026-11-24 : deux ou trois
 * cartes empilées couvraient la timeline). Une erreur passe devant le message affiché, qui
 * reprend sa place en tête de file.
 */
let queue: Notice[] = [];
const QUEUE_SIZE = 4;

/**
 * Une autre carte occupe le bas de l'écran (invitation « Essayer avec Bob ? ») : une seule carte
 * à la fois. Tant que `held`, les messages attendent dans la file, sauf une erreur qui passe ; le
 * message déjà affiché (hors erreur) y retourne en tête. Relâcher reprend la file.
 */
let held = false;

export function holdNotices(hold: boolean): void {
  if (hold === held) return;
  held = hold;
  const current = noticesStore.get()[0];
  if (hold) {
    if (!current || current.kind === "error") return;
    const timer = timers.get(current.id);
    if (timer?.handle) clearTimeout(timer.handle);
    timers.delete(current.id);
    queue = [current, ...queue].slice(0, QUEUE_SIZE);
    noticesStore.set([]);
    return;
  }
  const next = queue[0];
  if (!current && next) {
    queue = queue.slice(1);
    show(next);
  }
}

function lifetime(notice: Notice): number {
  return notice.action || notice.kind === "error" ? LONG_LIFETIME_MS : LIFETIME_MS;
}

function show(notice: Notice): void {
  noticesStore.set([notice]);
  start(notice.id, lifetime(notice));
}

/** Renvoie l'id du message : `dismiss(id)` le retire avant la fin (« Recherche… » terminée). */
export function notify(
  kind: Notice["kind"],
  text: string,
  action?: Notice["action"],
  more?: Notice["more"],
): string {
  const notice: Notice = { id: newId(), kind, text, action, more };
  noticeLogStore.set((log) =>
    [{ id: notice.id, kind, text, at: Date.now() }, ...log].slice(0, NOTICE_LOG_SIZE),
  );
  const current = noticesStore.get()[0];
  if (!current && (!held || kind === "error")) {
    show(notice);
    return notice.id;
  }
  if (current && kind === "error" && current.kind !== "error") {
    const timer = timers.get(current.id);
    if (timer?.handle) clearTimeout(timer.handle);
    timers.delete(current.id);
    queue = [current, ...queue].slice(0, QUEUE_SIZE);
    show(notice);
    return notice.id;
  }
  queue = [...queue, notice].slice(-QUEUE_SIZE);
  return notice.id;
}

/** Souris ou focus sur le message : il ne disparaît pas pendant qu'on le lit (WCAG 2.2.1). */
export function pauseNotice(id: string): void {
  const timer = timers.get(id);
  if (!timer?.handle) return;
  clearTimeout(timer.handle);
  timer.handle = null;
  timer.remaining -= Date.now() - timer.started;
}

export function resumeNotice(id: string): void {
  const timer = timers.get(id);
  if (!timer || timer.handle) return;
  start(id, Math.max(timer.remaining, RESUME_MIN_MS));
}

export function dismiss(id: string): void {
  const timer = timers.get(id);
  if (timer?.handle) clearTimeout(timer.handle);
  timers.delete(id);
  queue = queue.filter((n) => n.id !== id);
  const rest = noticesStore.get().filter((n) => n.id !== id);
  noticesStore.set(rest);
  const next = queue[0];
  if (rest.length === 0 && next && (!held || next.kind === "error")) {
    queue = queue.slice(1);
    show(next);
  }
}
