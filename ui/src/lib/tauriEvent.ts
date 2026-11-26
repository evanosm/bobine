import { useEffect, useRef } from "react";
import { reportIpcError } from "./ipc";

type Unlisten = () => void;

/**
 * S'abonne à un événement Tauri (`() => events.x.listen(...)`) et rend un désabonnement
 * SYNCHRONE. Désabonner avant que `listen` ait répondu (double montage de StrictMode, fermeture
 * rapide) coupe l'écoute dès qu'elle arrive, au lieu de la laisser fuir ; un échec de `listen`
 * est signalé au lieu de rester une promesse rejetée.
 */
export function listenSafe(subscribe: () => Promise<Unlisten>): Unlisten {
  let stop: Unlisten | null = null;
  let cancelled = false;
  subscribe().then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  }, reportIpcError);
  return () => {
    cancelled = true;
    stop?.();
    stop = null;
  };
}

type EventSource<T> = { listen: (cb: (event: { payload: T }) => void) => Promise<Unlisten> };

/** Abonnement d'un composant à un événement Tauri : le dernier `handler` est toujours appelé. */
export function useTauriEvent<T>(source: EventSource<T>, handler: (payload: T) => void): void {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(
    () => listenSafe(() => source.listen((event) => latest.current(event.payload))),
    [source],
  );
}
