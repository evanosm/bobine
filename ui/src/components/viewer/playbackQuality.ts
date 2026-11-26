import { commands, type PlaybackQuality } from "../../bindings";
import { pref, prefsStore, setPref, usePref } from "../../settings/prefs";

/**
 * Qualité de lecture du viewer (0.3) : Auto, Pleine, ½, ¼. Gardée dans les réglages de
 * l'utilisateur (`playback.quality`), envoyée au moteur au lancement et à chaque changement
 * (menu du viewer, actions du registre, fenêtre Réglages). Le moteur ne l'applique qu'en
 * lecture : à l'arrêt et à l'export, l'image est complète.
 */
export const PLAYBACK_QUALITIES: readonly PlaybackQuality[] = ["auto", "full", "half", "quarter"];

const KEY = "playback.quality";

export function playbackQuality(): PlaybackQuality {
  return pref<PlaybackQuality>(KEY);
}

export function usePlaybackQuality(): PlaybackQuality {
  return usePref<PlaybackQuality>(KEY);
}

export function setPlaybackQuality(quality: PlaybackQuality): void {
  setPref(KEY, quality);
}

/** Libellé court d'une part du cadre composée (½, ¼), `null` en pleine résolution. */
export function reducedLabel(scale: number): string | null {
  if (scale >= 0.99) return null;
  return scale >= 0.49 ? "½" : "¼";
}

/** Envoie le réglage au moteur tout de suite, puis à chaque changement. */
export function syncPlaybackQuality(): () => void {
  let sent: PlaybackQuality | null = null;
  const push = () => {
    const quality = playbackQuality();
    if (quality === sent) return;
    sent = quality;
    commands.setPlaybackQuality(quality).catch(() => {
      sent = null; // moteur pas prêt : renvoyé au prochain changement
    });
  };
  push();
  return prefsStore.subscribe(push);
}
