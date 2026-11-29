import type { ResourceState, ResourcesView } from "../bindings";
import { createStore } from "../lib/store";
import { CallError } from "./protocol";

/**
 * Ressources des plugins (lot 0.6.6-R) : fichiers déclarés dans le manifeste, téléchargés par
 * Bobine. Ici la partie PURE du pont (testée) : paramètres, accord de l'utilisateur, ordre des
 * appels. Les appels à Rust sont donnés par `pluginHost.ts` (`ResourceDeps`).
 */

/** Après un refus, le même plugin ne redemande pas avant ce délai (pas de dialog en boucle). */
export const REASK_AFTER_MS = 10_000;
export const MAX_RESOURCE_IDS = 64;

/** `resources.status` / `fetch` / `remove` : `{ ids? }`, ids courts ; absent = toutes. */
export function checkResourceIds(params: unknown): string[] | null {
  if (params === undefined || params === null) return null;
  if (typeof params !== "object") throw new CallError("invalid_params", "expected { ids? }");
  const ids = (params as Record<string, unknown>).ids;
  if (ids === undefined || ids === null) return null;
  if (
    !Array.isArray(ids) ||
    ids.length > MAX_RESOURCE_IDS ||
    !ids.every((id) => typeof id === "string" && /^[a-z0-9-]{1,40}$/.test(id))
  ) {
    throw new CallError("invalid_params", "ids: an array of resource ids");
  }
  return ids as string[];
}

/** Une demande d'accord affichée par `ResourcesConsentDialog`. */
export type ConsentRequest = {
  plugin: string;
  items: ResourceState[];
  /** Octets à télécharger (ce qui manque encore). */
  total: number;
  answer: (accepted: boolean) => void;
};

export const consentStore = createStore<ConsentRequest | null>(null);
const waiting: ConsentRequest[] = [];

/** Demande l'accord de l'utilisateur ; une seule demande à l'écran, les suivantes attendent. */
export function askConsent(plugin: string, items: ResourceState[]): Promise<boolean> {
  return new Promise((resolve) => {
    const total = items.reduce((sum, item) => sum + Math.max(item.size - item.downloaded, 0), 0);
    const request: ConsentRequest = {
      plugin,
      items,
      total,
      answer: (accepted) => {
        resolve(accepted);
        consentStore.set(waiting.shift() ?? null);
      },
    };
    if (consentStore.get()) waiting.push(request);
    else consentStore.set(request);
  });
}

/** Ce que le pont appelle (Rust par `commands`, le dialog par `askConsent`). */
export type ResourceDeps = {
  status: (extension: string, ids: string[] | null) => Promise<ResourcesView>;
  consent: (extension: string, key: string) => Promise<unknown>;
  fetch: (extension: string, ids: string[] | null) => Promise<ResourcesView>;
  ask: (plugin: string, items: ResourceState[]) => Promise<boolean>;
  now: () => number;
};

const refusedAt = new Map<string, number>();

/**
 * `resources.fetch` : rien à faire si tout est prêt ; sinon l'accord (une fois par version des
 * ressources), puis le téléchargement par Rust, qui répond quand tout est prêt ou en erreur.
 */
export async function fetchResources(
  deps: ResourceDeps,
  extension: string,
  plugin: string,
  ids: string[] | null,
): Promise<ResourceState[]> {
  const view = await deps.status(extension, ids);
  const missing = view.items.filter((item) => item.state !== "ready");
  if (missing.length === 0) return view.items;
  if (!view.consented) {
    const last = refusedAt.get(extension);
    if (last !== undefined && deps.now() - last < REASK_AFTER_MS) {
      throw new CallError("refused", "the user declined; ask again after a new user action");
    }
    if (!(await deps.ask(plugin, missing))) {
      refusedAt.set(extension, deps.now());
      throw new CallError("refused", "the user declined the download");
    }
    refusedAt.delete(extension);
    await deps.consent(extension, view.key);
  }
  return (await deps.fetch(extension, ids)).items;
}

/** Pour les tests : oublie les refus. */
export function resetRefusals(): void {
  refusedAt.clear();
}
