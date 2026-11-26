import { commands } from "../bindings";
import { reportIpcError } from "../lib/ipc";
import { createStore, useStoreSelector } from "../lib/store";
import { pref } from "../settings/prefs";
import { playheadStore, setPlaying } from "./playhead";

/**
 * Navette JKL (audit du 2026-11-24, P0-2) : L lit, chaque nouvel appui accélère (2x, 4x, 8x),
 * J fait de même en arrière, K arrête. K maintenu + J ou L = une image (la répétition de la
 * touche avance image par image). Hors de 1x, le moteur coupe le son ; en arrière ou au-delà
 * de 2x, il saute d'image en image (`player.rs`, seeks numérotés).
 */
export const shuttleStore = createStore<{ rate: number }>({ rate: 1 });

/** Paliers réglés (`editing.shuttleSpeeds`), sans le 1x. */
export function shuttleSpeeds(value: string = pref<string>("editing.shuttleSpeeds")): number[] {
  const speeds = value
    .split(",")
    .map(Number)
    .filter((n) => Number.isFinite(n) && n > 1);
  return speeds.length > 0 ? speeds : [2, 4, 8];
}

/**
 * Vitesse après un appui sur L (`direction` 1) ou J (-1) : à l'arrêt ou dans l'autre sens, on
 * repart à 1x dans ce sens ; dans le même sens, palier suivant (le dernier reste).
 */
export function nextRate(
  rate: number,
  playing: boolean,
  direction: 1 | -1,
  speeds: number[],
): number {
  if (!playing || Math.sign(rate) !== direction) return direction;
  const ladder = [1, ...speeds];
  const index = ladder.findIndex((speed) => speed >= Math.abs(rate) - 1e-6);
  const next = ladder[Math.min(index + 1, ladder.length - 1)] ?? 1;
  return direction * (index < 0 ? (ladder[ladder.length - 1] ?? 1) : next);
}

let kHeld = false;
let lastPress = 0;

function applyRate(rate: number): void {
  watchShuttle();
  if (shuttleStore.get().rate !== rate) {
    shuttleStore.set({ rate });
    void commands.setPlaybackRate(rate).catch(reportIpcError);
  }
}

/** Revient à 1x (sans toucher à la lecture). */
export function resetShuttle(): void {
  applyRate(1);
}

/** L (1) ou J (-1). Renvoie `false` si K est maintenu : l'appelant avance d'une image. */
export function shuttle(direction: 1 | -1): boolean {
  if (kHeld) return false;
  // Touche maintenue sans K : la répétition automatique ne doit pas grimper à 8x d'un coup.
  const now = performance.now();
  if (now - lastPress < 120) return true;
  lastPress = now;
  const { playing } = playheadStore.get();
  applyRate(nextRate(shuttleStore.get().rate, playing, direction, shuttleSpeeds()));
  if (!playing) setPlaying(true);
  return true;
}

/** Lecture directe à une vitesse donnée (Maj+Espace : revue rapide à 2x). */
export function shuttleAt(rate: number): void {
  applyRate(rate);
  setPlaying(true);
}

/** K : arrêt, retour à 1x. */
export function shuttleStop(): void {
  setPlaying(false);
  applyRate(1);
}

export function setKHeld(held: boolean): void {
  kHeld = held;
}

let watching = false;
/** Toute fin de lecture (Espace, fin de séquence) ramène la navette à 1x. */
export function watchShuttle(): void {
  if (watching) return;
  watching = true;
  playheadStore.subscribe(() => {
    if (!playheadStore.get().playing && shuttleStore.get().rate !== 1) applyRate(1);
  });
}

/** Vitesse affichée (badge du viewer) : 1 quand rien de spécial. */
export function useShuttleRate(): number {
  return useStoreSelector(shuttleStore, (s) => s.rate);
}
