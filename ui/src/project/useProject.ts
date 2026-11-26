import { commands, events, type Project, type ProjectStatus, type Sequence } from "../bindings";
import { createStore, useStore, useStoreSelector } from "../lib/store";
import { structuralShare } from "../lib/structuralShare";

/**
 * Le projet tel que le backend le connaît. L'UI n'a aucun état métier propre (knowledge/04) :
 * elle lit le projet au démarrage puis suit l'événement `ProjectChanged`, émis après chaque
 * transaction, annulation ou résultat de tâche de fond, quelle qu'en soit l'origine.
 *
 * Un seul abonnement pour toute l'app : chaque panneau lit ce store.
 */
export type ProjectState = { project: Project | null; status: ProjectStatus | null };

export const projectStore = createStore<ProjectState>({ project: null, status: null });

let started = false;

/** Démarre l'écoute (une fois, au lancement de l'app). */
export function startProjectSync(): void {
  if (started) return;
  started = true;
  void events.projectChanged.listen((event) => {
    projectStore.set((current) => ({
      // Les parties inchangées gardent leur référence : un composant qui lit un clip, une piste ou
      // les médias par sélecteur ne se re-rend que si ce qu'il lit a changé (T2).
      project: current.project
        ? structuralShare(current.project, event.payload.project)
        : event.payload.project,
      status: structuralShare(current.status, event.payload.status),
    }));
  });
  void Promise.all([commands.getProject(), commands.getProjectStatus()]).then(
    ([project, status]) => {
      projectStore.set((current) => (current.project ? current : { project, status }));
    },
  );
}

export function useProject(): Project | null {
  return useStore(projectStore).project;
}

export function useProjectStatus(): ProjectStatus | null {
  return useStoreSelector(projectStore, (state) => state.status);
}

/**
 * Lit une partie du projet : le composant ne se rend que si cette partie change. Grâce au partage
 * structurel, un sélecteur qui renvoie un objet du projet (un clip, une piste, `media`) est stable
 * tant que cet objet ne change pas. Ne jamais construire un nouvel objet ou tableau dans `select`.
 */
export function useProjectSelector<S>(select: (project: Project | null) => S): S {
  return useStoreSelector(projectStore, (state) => select(state.project));
}

/** La séquence affichée (le POC n'en montre qu'une). */
export function activeSequence(project: Project | null): Sequence | null {
  if (!project) return null;
  return project.sequences.find((s) => s.id === project.active_sequence) ?? null;
}

export function useSequence(): Sequence | null {
  return useProjectSelector(activeSequence);
}
