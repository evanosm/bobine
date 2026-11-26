import { useSyncExternalStore } from "react";

/**
 * Petit store observable, sans bibliothèque : une valeur, `get`, `set` et `subscribe`.
 * Sert pour l'ÉTAT D'AFFICHAGE partagé entre panneaux (sélection, zoom, layout…). L'état
 * métier, lui, vit dans Rust et n'arrive que par `ProjectChanged` (knowledge/04).
 */
export type Store<T> = {
  get: () => T;
  set: (next: T | ((current: T) => T)) => void;
  subscribe: (listener: () => void) => () => void;
};

export function createStore<T>(initial: T): Store<T> {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set: (next) => {
      const resolved = typeof next === "function" ? (next as (current: T) => T)(value) : next;
      if (Object.is(resolved, value)) return;
      value = resolved;
      for (const listener of listeners) listener();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** Lit un store dans un composant React (re-rendu à chaque changement). */
export function useStore<T>(store: Store<T>): T {
  return useSyncExternalStore(store.subscribe, store.get, store.get);
}

/**
 * Lit une partie d'un store : le composant ne se rend que si la partie choisie change
 * (`Object.is`). Le sélecteur doit renvoyer une valeur simple (nombre, texte, booléen).
 */
export function useStoreSelector<T, S>(store: Store<T>, select: (value: T) => S): S {
  const read = () => select(store.get());
  return useSyncExternalStore(store.subscribe, read, read);
}

/** Identifiant unique pour un nouvel objet (clip, piste, marqueur) : généré par l'appelant. */
export function newId(): string {
  return crypto.randomUUID();
}
