import { useSyncExternalStore } from "react";
import { commands } from "../bindings";
import { createStore, useStore, useStoreSelector } from "../lib/store";
import { secondsToFlicks } from "../time";

/**
 * Position de lecture vue par l'UI. Le moteur (Rust) a l'horloge maître ; l'UI l'interroge à
 * chaque image d'écran pendant la lecture (tête de lecture fluide), et plus rarement à l'arrêt.
 */
export type PlayheadState = { seconds: number; playing: boolean };

export const playheadStore = createStore<PlayheadState>({ seconds: 0, playing: false });

/**
 * Part du cadre que le moteur compose en ce moment (qualité de lecture, 0.3) : 1 = pleine,
 * 0,5 ou 0,25 quand la lecture est allégée. Toujours 1 à l'arrêt.
 */
export const renderScaleStore = createStore(1);

/**
 * Classe `playing` sur `<body>` pendant la lecture (V0) : le CSS y coupe flou et animations
 * décoratives (`styles/tokens.css`), pour ne pas recomposer la webview au-dessus de wgpu.
 */
export function syncPlayingClass(target: { classList: DOMTokenList }, playing: boolean): void {
  if (target.classList.contains("playing") !== playing) target.classList.toggle("playing", playing);
}

/** Rend l'objet courant quand rien ne change : les abonnés ne sont pas rendus à nouveau. */
export function nextPlayhead(
  current: PlayheadState,
  seconds: number,
  playing: boolean,
): PlayheadState {
  return current.seconds === seconds && current.playing === playing
    ? current
    : { seconds, playing };
}

let started = false;
/** Seek demandé par l'UI, pas encore confirmé par le moteur. */
let pendingSeek: number | null = null;
let seekFrame: number | null = null;
/** Lecture ou pause demandée par l'UI : le moteur la traite par message, un peu plus tard. */
let expected: { playing: boolean; until: number } | null = null;
let idleTimer: ReturnType<typeof setTimeout> | null = null;
/** Relance tout de suite la boucle d'interrogation lente (après Lecture). */
let wake: (() => void) | null = null;

export function startPlayheadSync(): void {
  if (started) return;
  started = true;
  playheadStore.subscribe(() => syncPlayingClass(document.body, playheadStore.get().playing));
  const poll = async () => {
    idleTimer = null;
    try {
      const head = await commands.getPlayhead();
      renderScaleStore.set(head.render_scale ?? 1);
      if (expected && (head.playing === expected.playing || performance.now() > expected.until))
        expected = null;
      // Tant que le moteur n'a pas pris la demande de lecture ou de pause, l'état optimiste fait foi.
      if (!expected) {
        // Pendant un glissement, la position locale fait foi (sinon la tête « recule »).
        playheadStore.set((current) =>
          nextPlayhead(
            current,
            pendingSeek == null ? (head.seconds ?? 0) : current.seconds,
            head.playing,
          ),
        );
      }
    } catch {
      // le moteur n'est pas prêt : on réessaie au prochain tour
    }
    if (playheadStore.get().playing) requestAnimationFrame(() => void poll());
    else idleTimer = setTimeout(() => void poll(), 150);
  };
  wake = () => {
    // Pas de minuteur : une interrogation est en cours, elle repartira au bon rythme.
    if (idleTimer == null) return;
    clearTimeout(idleTimer);
    void poll();
  };
  void poll();
}

/** Lance ou arrête la lecture en montrant tout de suite le nouvel état (icône, tête, timecode). */
export function setPlaying(playing: boolean): void {
  expected = { playing, until: performance.now() + 500 };
  playheadStore.set((current) => nextPlayhead(current, current.seconds, playing));
  void (playing ? commands.play() : commands.pause());
  if (playing) wake?.();
}

export function togglePlayback(): void {
  setPlaying(!playheadStore.get().playing);
}

/**
 * Déplace la tête de lecture. Les seeks rapprochés (glissement sur la règle) sont regroupés
 * à un par image d'écran : chaque seek relance les décodeurs.
 */
export function seekTo(seconds: number): void {
  const clamped = Math.max(0, seconds);
  pendingSeek = clamped;
  playheadStore.set((current) => ({ ...current, seconds: clamped }));
  if (seekFrame != null) return;
  seekFrame = requestAnimationFrame(() => {
    seekFrame = null;
    const target = pendingSeek;
    if (target == null) return;
    void commands.seek(secondsToFlicks(target)).finally(() => {
      // Laisse au moteur le temps d'appliquer le seek avant de relire sa position.
      setTimeout(() => {
        if (pendingSeek === target) pendingSeek = null;
      }, 120);
    });
  });
}

export function usePlayhead(): PlayheadState {
  return useStore(playheadStore);
}

/** Lecture en cours ou non : ne rend à nouveau qu'au changement, pas à chaque image. */
export function usePlaying(): boolean {
  return useSyncExternalStore(playheadStore.subscribe, playingSnapshot, playingSnapshot);
}
const playingSnapshot = () => playheadStore.get().playing;

const PLAYING: PlayheadState = { seconds: 0, playing: true };
const pausedSnapshot = () => {
  const state = playheadStore.get();
  return state.playing ? PLAYING : state;
};
/**
 * La tête de lecture pour ce qui ne s'affiche qu'à l'arrêt (poignées du viewer) : pendant la
 * lecture, un état fixe, donc aucun rendu par image.
 */
export function usePausedPlayhead(): PlayheadState {
  return useSyncExternalStore(playheadStore.subscribe, pausedSnapshot, pausedSnapshot);
}

/**
 * Montre tout de suite `seconds`, à l'arrêt, avant que le moteur ait changé de contenu (moniteur
 * source) : la position locale fait foi jusqu'au `seekTo` qui suit.
 */
export function holdPosition(seconds: number): void {
  if (playheadStore.get().playing) setPlaying(false);
  pendingSeek = Math.max(0, seconds);
  playheadStore.set({ seconds: pendingSeek, playing: false });
}

/**
 * Une partie de la position de lecture : le composant ne se rend que si elle change, pas à
 * chaque image d'écran pendant la lecture (audit panels-3).
 */
export function usePlayheadSelector<S>(select: (state: PlayheadState) => S): S {
  return useStoreSelector(playheadStore, select);
}

/** Position arrondie à `rate` valeurs par seconde pendant la lecture, exacte à l'arrêt. */
export function quantizedSeconds({ seconds, playing }: PlayheadState, rate: number): number {
  return playing ? Math.floor(seconds * rate) / rate : seconds;
}
