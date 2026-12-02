import type { ContextRef } from "../../bindings";
import { createStore } from "../../lib/store";
import { rectOf as defaultRectOf } from "./pick/picker";
import type { Rect } from "./pick/timelinePick";

/**
 * Curseur « Bob » (V2, knowledge/12 « Curseur de l'agent ») : piloté par les VRAIES
 * opérations, jamais par une animation décorative.
 * - pendant l'attente du modèle, il ne bouge pas et affiche « réflexion… » ;
 * - pendant une requête en lecture seule, il désigne ce que l'agent lit ;
 * - quand la proposition arrive, il rejoue chaque commande : il va à la cible et la surligne,
 *   un déplacement de `MOVE_MS` (150 à 250 ms), sans attente artificielle ; « Passer » saute.
 * Le même curseur sert au client MCP, avec son nom (« Claude Desktop »).
 *
 * Coût nul quand il est caché : aucun minuteur ni `requestAnimationFrame`. Le déplacement est un
 * ressort sans rebond et le flottement au repos une animation CSS (`AgentCursor.tsx`), coupés par
 * `reduced-motion`.
 */
export const MOVE_MS = 200;
/** Nom de l'agent intégré (personnage, comme le curseur et la pastille ; pas traduit). */
export const AGENT_NAME = "Bob";

/** Le curseur s'efface après la dernière étape. */
export const HIDE_AFTER_MS = 1500;

export type CursorStatus = "hidden" | "thinking" | "reading" | "replaying" | "done";

export type CursorState = {
  status: CursorStatus;
  /** « Bob », ou le nom du client MCP. */
  name: string;
  /** Pointe du curseur (coordonnées de la fenêtre). */
  x: number;
  y: number;
  /** Cible surlignée. */
  highlight: Rect | null;
  /** Ce que fait l'agent (« lit le transcript », libellé de la commande). */
  label: string | null;
  /** Étape du rejeu en cours (index), pour surligner la commande dans la liste. */
  step: number | null;
};

const HIDDEN: CursorState = {
  status: "hidden",
  name: AGENT_NAME,
  x: 0,
  y: 0,
  highlight: null,
  label: null,
  step: null,
};

export const cursorStore = createStore<CursorState>(HIDDEN);

/** Où trouver une référence à l'écran (remplacé dans les tests). */
type Resolve = (ref: ContextRef) => Rect | null;

let timers: ReturnType<typeof setTimeout>[] = [];

function clearTimers(): void {
  for (const t of timers) clearTimeout(t);
  timers = [];
}

function later(ms: number, run: () => void): void {
  const timer = setTimeout(() => {
    timers = timers.filter((t) => t !== timer);
    run();
  }, ms);
  timers.push(timer);
}

function reducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

/**
 * La partie visible d'une cible : rognée au panneau qui la contient (sinon à la fenêtre), pour que
 * le contour ne passe jamais sur un autre élément (2026-12-02). `null` si presque rien ne se voit.
 */
function visiblePart(rect: Rect): Rect | null {
  if (typeof document === "undefined" || typeof window === "undefined") return rect;
  let bounds = { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight };
  if (typeof document.elementFromPoint === "function") {
    const under = document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2);
    const panel = under?.closest(".panel-card");
    if (panel) bounds = panel.getBoundingClientRect();
  }
  const left = Math.max(rect.x, bounds.left);
  const top = Math.max(rect.y, bounds.top);
  const right = Math.min(rect.x + rect.width, bounds.right);
  const bottom = Math.min(rect.y + rect.height, bounds.bottom);
  if (right - left < 4 || bottom - top < 4) return null;
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/** Premier rectangle visible trouvé parmi les références. */
function firstRect(refs: ContextRef[], resolve: Resolve): Rect | null {
  for (const ref of refs) {
    const rect = resolve(ref);
    const shown = rect && visiblePart(rect);
    if (shown) return shown;
  }
  return null;
}

/**
 * La cible suivie : tant que le curseur en montre une, sa place est recalculée à chaque image
 * d'écran (zoom, défilement ou recadrage de la timeline pendant que Bob travaille, 2026-12-02).
 * Rien ne tourne quand le curseur est caché ou réfléchit.
 */
let followed: { refs: ContextRef[]; resolve: Resolve } | null = null;
let followFrame: number | null = null;

function follow(refs: ContextRef[], resolve: Resolve): void {
  followed = { refs, resolve };
  if (followFrame !== null || typeof requestAnimationFrame !== "function") return;
  const tick = () => {
    followFrame = null;
    if (!followed) return;
    const rect = firstRect(followed.refs, followed.resolve);
    cursorStore.set((s) => {
      const same =
        rect !== null &&
        s.highlight !== null &&
        Math.abs(rect.x - s.highlight.x) < 0.5 &&
        Math.abs(rect.y - s.highlight.y) < 0.5 &&
        Math.abs(rect.width - s.highlight.width) < 0.5 &&
        Math.abs(rect.height - s.highlight.height) < 0.5;
      if (same || (rect === null && s.highlight === null)) return s;
      return { ...s, highlight: rect, ...(rect ? tipOf(rect) : {}) };
    });
    followFrame = requestAnimationFrame(tick);
  };
  followFrame = requestAnimationFrame(tick);
}

function unfollow(): void {
  followed = null;
  if (followFrame !== null && typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(followFrame);
  }
  followFrame = null;
}

/** Pointe du curseur sur une cible : son coin haut-gauche, légèrement à l'intérieur. */
function tipOf(rect: Rect): { x: number; y: number } {
  return {
    x: rect.x + Math.min(16, rect.width / 2),
    y: rect.y + Math.min(12, rect.height / 2),
  };
}

/** Point de départ du curseur la première fois : l'élément `[data-agent-anchor]` (le champ). */
function anchor(): { x: number; y: number } | null {
  if (typeof document === "undefined") return null;
  const element = document.querySelector("[data-agent-anchor]");
  if (!element) return null;
  const r = element.getBoundingClientRect();
  return { x: r.left + 12, y: r.top + 8 };
}

/** Attente du modèle : le curseur ne bouge pas, il affiche « réflexion… ». */
export function cursorThinking(name = AGENT_NAME): void {
  clearTimers();
  unfollow();
  cursorStore.set((s) => {
    const start = s.x === 0 && s.y === 0 ? anchor() : null;
    return {
      ...s,
      ...(start ?? {}),
      status: "thinking",
      name,
      label: null,
      step: null,
      highlight: null,
    };
  });
}

/** Une lecture : le curseur va sur ce qui est lu. Sans cible visible, il reste où il est. */
export function cursorRead(
  refs: ContextRef[],
  label: string,
  name = AGENT_NAME,
  resolve: Resolve = defaultRectOf,
): void {
  clearTimers();
  const rect = firstRect(refs, resolve);
  if (rect) follow(refs, resolve);
  cursorStore.set((s) => ({
    ...s,
    status: "reading",
    name,
    label,
    step: null,
    highlight: rect,
    ...(rect ? tipOf(rect) : {}),
  }));
}

/** Un client MCP ne dit pas quand il a fini : le curseur s'efface après ce délai sans activité. */
export const MCP_IDLE_HIDE_MS = 6000;

/**
 * Lecture d'un client MCP : comme `cursorRead`, puis le curseur flotte sur place et s'efface
 * après `MCP_IDLE_HIDE_MS` si aucune autre lecture ou transaction n'arrive.
 */
export function mcpCursorRead(
  refs: ContextRef[],
  label: string,
  name: string,
  resolve: Resolve = defaultRectOf,
): void {
  cursorRead(refs, label, name, resolve);
  later(MCP_IDLE_HIDE_MS, hideCursor);
}

export type ReplayStep = { refs: ContextRef[]; label: string };

/**
 * Rejoue une proposition : une étape par commande, `MOVE_MS` chacune. Les commandes sans
 * cible visible (format, compositions) ne déplacent pas le curseur. `reduced-motion` : pas de
 * rejeu, le curseur se pose directement sur la dernière cible.
 */
export function replay(
  steps: ReplayStep[],
  name = AGENT_NAME,
  resolve: Resolve = defaultRectOf,
  reduced = reducedMotion(),
): void {
  clearTimers();
  const visible = steps
    .map((step, index) => ({ ...step, index, rect: firstRect(step.refs, resolve) }))
    .filter((s) => s.rect !== null);
  if (visible.length === 0) {
    hideCursor();
    return;
  }
  const show = (s: (typeof visible)[number], status: CursorStatus) => {
    follow(s.refs, resolve);
    cursorStore.set((c) => ({
      ...c,
      status,
      name,
      label: s.label,
      step: s.index,
      highlight: s.rect,
      ...(s.rect ? tipOf(s.rect) : {}),
    }));
  };
  if (reduced) {
    const last = visible.at(-1);
    if (last) show(last, "done");
    later(HIDE_AFTER_MS, hideCursor);
    return;
  }
  visible.forEach((s, i) => {
    later(i * MOVE_MS, () => show(s, "replaying"));
  });
  later((visible.length - 1) * MOVE_MS + MOVE_MS, () =>
    cursorStore.set((c) => ({ ...c, status: "done" })),
  );
  later(visible.length * MOVE_MS + HIDE_AFTER_MS, hideCursor);
}

/** « Passer » : le rejeu s'arrête, le curseur s'efface. */
export function skipReplay(): void {
  hideCursor();
}

/** Amène le curseur sur une seule cible (clic sur une commande de la liste). */
export function pointAt(
  refs: ContextRef[],
  label: string,
  step: number | null,
  name = AGENT_NAME,
  resolve: Resolve = defaultRectOf,
): void {
  clearTimers();
  const rect = firstRect(refs, resolve);
  if (!rect) return;
  follow(refs, resolve);
  cursorStore.set((s) => ({
    ...s,
    status: "done",
    name,
    label,
    step,
    highlight: rect,
    ...tipOf(rect),
  }));
  later(HIDE_AFTER_MS, hideCursor);
}

export function hideCursor(): void {
  clearTimers();
  unfollow();
  cursorStore.set((s) => ({ ...HIDDEN, x: s.x, y: s.y }));
}

/** Minuteurs en cours (tests : le curseur au repos n'en laisse aucun). */
export function pendingTimers(): number {
  return timers.length;
}
