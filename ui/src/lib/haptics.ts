import { commands } from "../bindings";

/**
 * Retour du trackpad quand un glisser s'aimante (coupe, tête de lecture, refonte UI). Jamais en
 * rafale : au plus un retour par 80 ms (charte native, docs/ux-refonte/research/research-3-natif.md
 * règle 37). Sous macOS, `snap_feedback` joue le motif « alignement » de NSHapticFeedbackManager
 * (`crates/app/src/native.rs`) ; ailleurs, rien ne vibre et aucun appel ne part.
 */
export const SNAP_INTERVAL_MS = 80;

/** Limiteur : renvoie `true` quand le retour part, `false` s'il tombe trop près du précédent. */
export function createSnapFeedback(
  fire: () => void,
  now: () => number = () => performance.now(),
): () => boolean {
  let last = Number.NEGATIVE_INFINITY;
  return () => {
    const at = now();
    if (at - last < SNAP_INTERVAL_MS) return false;
    last = at;
    fire();
    return true;
  };
}

const IS_MAC = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);

/** À appeler à chaque aimantation : le limiteur décide si le trackpad répond. */
export const snapFeedback: () => boolean = createSnapFeedback(() => {
  if (IS_MAC) commands.snapFeedback().catch(() => {});
});
