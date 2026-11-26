import { formatCombo, shortcutFor } from "../../actions/shortcuts";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { textOf } from "../../project/clipSource";
import { proposalStore } from "../../project/proposal";
import { activeSequence, projectStore } from "../../project/useProject";
import { pref } from "../../settings/prefs";
import { exportStatusStore } from "../export/exportStore";
import { markTipSeen, onboardingStore } from "./onboarding";
import { tourInviteStore, tourStore } from "./tour";

/**
 * Astuces contextuelles (V9, knowledge/12) : une phrase à la PREMIÈRE utilisation d'une
 * fonction, une seule fois (`onboarding.json`), jamais pendant la découverte guidée. Pas de
 * checklist. Chaque astuce est déclenchée par un changement d'état observé ici, pas par le
 * composant concerné : ajouter une astuce = une ligne dans `startTipsSync`.
 */
export type TipId = "firstClip" | "textClip" | "proposal" | "exported";

/** Raccourci actuel d'une action, lisible dans une phrase (personnalisation comprise). */
export function comboLabel(actionId: string, fallback: string): string {
  const shortcut = shortcutFor(actionId) ?? fallback;
  // « ␣ » se lit mal au milieu d'une phrase.
  return shortcut === "space" ? tk("tips.space") : formatCombo(shortcut);
}

export const TIP_IDS: readonly TipId[] = ["firstClip", "textClip", "proposal", "exported"];

export function tipText(id: TipId): string {
  return tk(`tips.${id}`, {
    play: comboLabel("playback.toggle", "space"),
    blade: comboLabel("timeline.toolBlade", "b"),
    palette: comboLabel("view.palette", "mod+k"),
    undo: comboLabel("edit.undo", "mod+z"),
  });
}

/** Vrai si l'astuce doit s'afficher maintenant (testé). */
export function shouldShowTip(id: TipId, seen: readonly string[], touring: boolean): boolean {
  return !touring && !seen.includes(id);
}

export function showTipOnce(id: TipId): void {
  // Réglage « Afficher les astuces » : coupé, elles restent lisibles dans le menu Aide.
  if (!pref<boolean>("agent.tips")) return;
  const touring = tourStore.get() !== null;
  if (!shouldShowTip(id, onboardingStore.get().tips, touring)) return;
  markTipSeen(id);
  // « Compris » ferme le message (et le garde affiché plus longtemps, le temps de lire).
  notify("info", tipText(id), { label: tk("tips.ok"), run: () => {} });
}

let invited = false;

/**
 * Au premier clip posé : propose la découverte (une fois par session) si elle n'a jamais été
 * vue ou refusée et qu'un clip avec du son peut servir d'exemple. Vrai si l'invite est affichée
 * (elle remplace alors l'astuce du premier clip).
 */
function inviteTourOnce(): boolean {
  if (invited || onboardingStore.get().tourSeen || tourStore.get() !== null) return false;
  if (!pref<boolean>("agent.tips")) return false;
  const sequence = activeSequence(projectStore.get().project);
  const hasSound = sequence?.tracks.some((t) => t.kind === "audio" && t.clips.length > 0);
  if (!hasSound) return false;
  invited = true;
  tourInviteStore.set(true);
  return true;
}

function counts(): { project: string | null; clips: number; texts: number } {
  const project = projectStore.get().project;
  const clips = activeSequence(project)?.tracks.flatMap((t) => t.clips) ?? [];
  return {
    project: project?.id ?? null,
    clips: clips.length,
    texts: clips.filter((c) => textOf(c) !== null).length,
  };
}

let started = false;

export function startTipsSync(): void {
  if (started) return;
  started = true;
  let previous = counts();
  projectStore.subscribe(() => {
    const next = counts();
    // Un projet ouvert arrive avec ses clips : ce n'est pas une première utilisation.
    if (next.project === previous.project) {
      if (previous.clips === 0 && next.clips > 0 && !inviteTourOnce()) showTipOnce("firstClip");
      if (next.texts > previous.texts) showTipOnce("textClip");
    }
    previous = next;
  });
  proposalStore.subscribe(() => {
    if (proposalStore.get()) showTipOnce("proposal");
  });
  exportStatusStore.subscribe(() => {
    if (exportStatusStore.get()?.state === "done") showTipOnce("exported");
  });
}
