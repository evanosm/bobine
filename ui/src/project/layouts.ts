import { type Command_Deserialize, commands, type Sequence } from "../bindings";
import i18n from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { newId } from "../lib/store";
import { selectionStore } from "../state/selection";
import { run } from "./dispatch";
import { activeSequence, projectStore } from "./useProject";

/**
 * « Mise en page » (2026-11-30) : les mises en page que Bob connaît (`layout.*` de `apply_preset`)
 * posées depuis le menu d'un clip. Le calcul est celui du Rust (`plan_layout`, même code que Bob) :
 * ici seulement le choix des clips et leur ordre. Chaque clip remplit sa case bord à bord.
 */
export const LAYOUTS = [
  { id: "stack2", count: 2 },
  { id: "stack3", count: 3 },
  { id: "side2", count: 2 },
  { id: "facecam", count: 2 },
] as const;

export type LayoutId = (typeof LAYOUTS)[number]["id"];

/**
 * Les clips image de la sélection, dans l'ordre des cases : de la piste la plus haute à la plus
 * basse, puis dans le temps (haut → bas, ou gauche → droite). Ni son, ni sous-titres.
 */
export function layoutClips(sequence: Sequence | null, selected: string[]): string[] {
  if (!sequence) return [];
  const ordered: { id: string; track: number; start: number }[] = [];
  sequence.tracks.forEach((track, index) => {
    if (track.kind !== "video" || track.role === "captions") return;
    for (const clip of track.clips) {
      if (selected.includes(clip.id) && clip.source.type === "media") {
        ordered.push({ id: clip.id, track: index, start: clip.timeline_start });
      }
    }
  });
  ordered.sort((a, b) => a.track - b.track || a.start - b.start);
  return ordered.map((c) => c.id);
}

/** La mise en page `id` est possible avec la sélection actuelle (le bon nombre de clips image). */
export function canApplyLayout(id: LayoutId): boolean {
  const sequence = activeSequence(projectStore.get().project);
  const wanted = LAYOUTS.find((l) => l.id === id)?.count;
  return layoutClips(sequence, selectionStore.get().clips).length === wanted;
}

export async function applyLayout(id: LayoutId): Promise<void> {
  const sequence = activeSequence(projectStore.get().project);
  const clips = layoutClips(sequence, selectionStore.get().clips);
  if (!sequence || !canApplyLayout(id)) return;
  try {
    const list = await commands.planLayout(id, clips, `lay-${newId()}`);
    // `Command` (sortie du Rust) et `Command_Deserialize` (entrée) décrivent le même JSON.
    const ok = await run("history.layout", list as unknown as Command_Deserialize[]);
    if (ok) notify("ok", i18n.t("timeline.layoutDone"));
  } catch (error) {
    if (typeof error === "string") {
      notify("error", i18n.t("timeline.layoutFailed", { reason: error }));
    } else reportIpcError(error);
  }
}
