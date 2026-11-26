import { useCallback, useEffect, useRef, useState } from "react";
import { type BrowserError, type Crumb, commands, type DirEntry } from "../../bindings";

/** Taille d'une page demandée à Rust : l'UI se remplit au fil des pages, sans attendre. */
const PAGE = 400;
const SEARCH_LIMIT = 2000;

export type DirectoryState = {
  status: "idle" | "loading" | "ready" | "error";
  /** Dossier affiché (chemin canonique renvoyé par Rust). */
  dir: string;
  crumbs: Crumb[];
  entries: DirEntry[];
  /** Encore des pages à venir. */
  partial: boolean;
  error: BrowserError | null;
  /** Recherche dans les sous-dossiers en cours ou affichée. */
  searching: boolean;
  truncated: boolean;
};

const EMPTY: DirectoryState = {
  status: "idle",
  dir: "",
  crumbs: [],
  entries: [],
  partial: false,
  error: null,
  searching: false,
  truncated: false,
};

function asError(error: unknown): BrowserError {
  if (typeof error === "object" && error !== null && "code" in error) return error as BrowserError;
  return { code: "io", message: String(error) };
}

/**
 * Contenu d'un dossier, chargé page par page (un dossier de 50 000 bruitages s'affiche dès la
 * première page). Avec `deepQuery`, la liste devient le résultat d'une recherche dans les
 * sous-dossiers (faite par Rust, arrêtée si une autre la remplace).
 */
export function useDirectory(
  path: string | null,
  deepQuery: string,
): DirectoryState & {
  reload: () => void;
} {
  const [state, setState] = useState<DirectoryState>(EMPTY);
  const [nonce, setNonce] = useState(0);
  const turn = useRef(0);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `nonce` relance le listage (Actualiser)
  useEffect(() => {
    const mine = ++turn.current;
    if (!path) {
      setState(EMPTY);
      return;
    }
    setState((s) => ({ ...EMPTY, status: "loading", dir: s.dir === path ? s.dir : path }));
    let offset = 0;
    let collected: DirEntry[] = [];
    const next = () => {
      void commands
        .browserList(path, offset, PAGE)
        .then((listing) => {
          if (turn.current !== mine) return;
          collected = offset === 0 ? listing.page.entries : [...collected, ...listing.page.entries];
          offset += listing.page.entries.length;
          setState({
            status: "ready",
            dir: listing.dir,
            crumbs: listing.crumbs,
            entries: collected,
            partial: !listing.page.done,
            error: null,
            searching: false,
            truncated: false,
          });
          if (!listing.page.done && listing.page.entries.length > 0) next();
        })
        .catch((error: unknown) => {
          if (turn.current !== mine) return;
          setState({ ...EMPTY, status: "error", dir: path, error: asError(error) });
        });
    };
    next();
  }, [path, nonce]);

  // Recherche dans les sous-dossiers : après une courte pause de frappe.
  const [deep, setDeep] = useState<{ query: string; entries: DirEntry[]; truncated: boolean }>();
  const searchTurn = useRef(0);
  useEffect(() => {
    const query = deepQuery.trim();
    const mine = ++searchTurn.current;
    if (!path || query.length < 2) {
      setDeep(undefined);
      return;
    }
    const timer = setTimeout(() => {
      void commands
        .browserSearch(path, query, SEARCH_LIMIT)
        .then((result) => {
          if (searchTurn.current === mine) {
            setDeep({ query, entries: result.entries, truncated: result.truncated });
          }
        })
        .catch(() => {
          if (searchTurn.current === mine) setDeep({ query, entries: [], truncated: false });
        });
    }, 180);
    return () => clearTimeout(timer);
  }, [path, deepQuery]);

  const reload = useCallback(() => setNonce((n) => n + 1), []);
  const wantsDeep = !!path && deepQuery.trim().length >= 2;
  if (wantsDeep && state.status === "ready") {
    return {
      ...state,
      entries: deep?.entries ?? [],
      partial: false,
      searching: true,
      truncated: deep?.truncated ?? false,
      status: deep ? "ready" : "loading",
      reload,
    };
  }
  return { ...state, reload };
}
