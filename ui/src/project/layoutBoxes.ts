import { commands } from "../bindings";
import type { LayoutView } from "../components/ai/pick/viewerPick";
import { NO_LAYOUT } from "../components/ai/pick/viewerPick";
import { reportIpcError } from "../lib/ipc";
import { createStore, useStore } from "../lib/store";
import { secondsToFlicks } from "../time";
import { playheadStore } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Autolayout (0.6-G) : places des enfants rangés et boîtes des groupes à la tête de lecture.
 * Calculées par Rust (`layout_boxes`, le MÊME calcul que le rendu) : l'UI ne range rien elle-même.
 * Redemandées quand le projet change ou que la tête de lecture bouge (une demande à la fois, la
 * plus récente gagne). Rien n'est demandé sans groupe dans la séquence.
 */
export const layoutBoxesStore = createStore<LayoutView>(NO_LAYOUT);

let started = false;

export function startLayoutBoxes(): void {
  if (started) return;
  started = true;
  let lastProject: unknown = null;
  let lastTime = -1;
  let ticket = 0;
  let busy = false;
  let again = false;
  const refresh = () => {
    const project = projectStore.get().project;
    const sequence = activeSequence(project);
    const hasGroups = sequence?.tracks.some((t) => t.clips.some((c) => c.source.type === "group"));
    if (!hasGroups) {
      if (layoutBoxesStore.get() !== NO_LAYOUT) layoutBoxesStore.set(NO_LAYOUT);
      lastProject = project;
      return;
    }
    // Pendant la lecture, l'overlay est masqué : rien à demander.
    if (playheadStore.get().playing) return;
    const time = secondsToFlicks(playheadStore.get().seconds);
    if (project === lastProject && time === lastTime) return;
    if (busy) {
      again = true;
      return;
    }
    lastProject = project;
    lastTime = time;
    busy = true;
    const mine = ++ticket;
    void commands
      .layoutBoxes(time)
      .then((boxes) => {
        if (mine !== ticket) return;
        layoutBoxesStore.set({
          offsets: new Map(boxes.offsets.map((o) => [o.clip, { x: o.x ?? 0, y: o.y ?? 0 }])),
          groups: new Map(
            boxes.groups.map((g) => [g.clip, { width: g.width ?? 0, height: g.height ?? 0 }]),
          ),
        });
      })
      .catch(reportIpcError)
      .finally(() => {
        busy = false;
        if (again) {
          again = false;
          refresh();
        }
      });
  };
  projectStore.subscribe(refresh);
  playheadStore.subscribe(refresh);
  refresh();
}

export function useLayoutBoxes(): LayoutView {
  return useStore(layoutBoxesStore);
}
