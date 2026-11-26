/**
 * Les trois gestes de `Ctrl+<` / `Cmd+<` (V2, knowledge/12 « Invocation »), sur la même touche :
 * - appui bref : déplie la sidebar de l'agent et place le curseur dans son champ ; un second
 *   appui bref la replie ;
 * - maintien : parle tant que la touche est maintenue, transcription au relâchement ;
 * - double appui : mains libres, jusqu'à Échap ou un nouvel appui.
 *
 * Machine à états pure (le temps est passé en paramètre), testée dans `agentKey.test.ts`.
 * Le clavier (`useAgentActions`) appelle `down` et `up` ; les effets sont des callbacks.
 */
/** Au-delà, l'appui est un maintien (parler). */
export const HOLD_MS = 300;
/** Deux appuis brefs plus rapprochés : double appui (mains libres). */
export const DOUBLE_MS = 300;

export type AgentKeyEffects = {
  /** Appui bref : déplie et donne le focus, ou replie si c'est déjà fait. */
  toggle: () => void;
  /** Commence l'écoute (maintien ou mains libres) ; la sidebar se déplie pour montrer le texte. */
  startListening: (handsFree: boolean) => void;
  /** Termine l'écoute et transcrit (relâchement, ou nouvel appui en mains libres). */
  stopListening: () => void;
};

type Mode =
  | { kind: "idle"; lastTap: number | null }
  | { kind: "pressed"; at: number; previousTap: number | null }
  | { kind: "holding" }
  | { kind: "handsFree" };

export class AgentKey {
  private mode: Mode = { kind: "idle", lastTap: null };
  private holdTimer: ReturnType<typeof setTimeout> | null = null;

  private readonly effects: AgentKeyEffects;

  constructor(effects: AgentKeyEffects) {
    this.effects = effects;
  }

  /** Touche enfoncée (les répétitions automatiques du clavier sont ignorées par l'appelant). */
  down(now: number): void {
    if (this.mode.kind === "handsFree") {
      // Nouvel appui en mains libres : fin de l'écoute.
      this.mode = { kind: "idle", lastTap: null };
      this.effects.stopListening();
      return;
    }
    const previousTap = this.mode.kind === "idle" ? this.mode.lastTap : null;
    this.mode = { kind: "pressed", at: now, previousTap };
    this.clearHold();
    this.holdTimer = setTimeout(() => this.onHold(), HOLD_MS);
  }

  /** Touche relâchée. */
  up(now: number): void {
    this.clearHold();
    const mode = this.mode;
    if (mode.kind === "holding") {
      this.mode = { kind: "idle", lastTap: null };
      this.effects.stopListening();
      return;
    }
    if (mode.kind !== "pressed") return;
    // Second appui bref peu après le premier : mains libres (le premier a déjà déplié la sidebar,
    // ou l'écoute la dépliera).
    if (mode.previousTap !== null && mode.at - mode.previousTap <= DOUBLE_MS) {
      this.mode = { kind: "handsFree" };
      this.effects.startListening(true);
      return;
    }
    this.mode = { kind: "idle", lastTap: now };
    this.effects.toggle();
  }

  /** Échap pendant l'écoute : l'appelant annule ; on revient au repos. */
  reset(): void {
    this.clearHold();
    this.mode = { kind: "idle", lastTap: null };
  }

  get listening(): boolean {
    return this.mode.kind === "holding" || this.mode.kind === "handsFree";
  }

  private onHold(): void {
    this.holdTimer = null;
    if (this.mode.kind !== "pressed") return;
    this.mode = { kind: "holding" };
    this.effects.startListening(false);
  }

  private clearHold(): void {
    if (this.holdTimer !== null) clearTimeout(this.holdTimer);
    this.holdTimer = null;
  }
}
