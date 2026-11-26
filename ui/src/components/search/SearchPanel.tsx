import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TranscriptHit } from "../../bindings";
import { useStore } from "../../lib/store";
import { run, translateCommandError } from "../../project/dispatch";
import { hitFavorite, toggleHitFavoriteCommands } from "../../project/source";
import { useProject } from "../../project/useProject";
import { flicksToSeconds, formatTimecode } from "../../time";
import { aiStatusesStore } from "../ai/models";
import { timelineStore } from "../timeline/viewState";
import { IconButton } from "../ui/Button";
import { AppendIcon, InsertIcon, StarIcon } from "../ui/icons";
import { SearchField } from "../ui/SearchField";
import { highlightParts } from "./highlight";
import { addPhrase, openPhrase, searchPhrases } from "./searchIndex";

/**
 * Recherche dans les transcripts de TOUS les rushes (V1, onglet « Phrases » de la bibliothèque
 * et layout Dérush) : une phrase, la liste des passages trouvés ; cliquer ouvre le média au
 * passage dans le moniteur source, points I/O déjà posés dessus. Deux boutons au survol posent le
 * passage sur la timeline sans autre geste. L'étoile le marque comme favori (`SetMediaRange`,
 * annulable). Rien n'est bloqué en attendant l'offre Pro (V8).
 */
export function SearchPanel() {
  const { t } = useTranslation();
  const project = useProject();
  const statuses = useStore(aiStatusesStore);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<TranscriptHit[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const transcribed = Object.values(statuses).filter((s) => s.state === "ready").length;

  // Recherche 250 ms après la dernière frappe : pas d'appel par touche.
  useEffect(() => {
    const text = query.trim();
    setError(null);
    if (!text) {
      setHits(null);
      setSearching(false);
      return;
    }
    let cancelled = false;
    setSearching(true);
    const timer = setTimeout(() => {
      void searchPhrases(text)
        .then((found) => {
          if (!cancelled) setHits(found);
        })
        .catch((e: unknown) => {
          // Une erreur n'est pas « aucun résultat » : on la dit.
          if (!cancelled) {
            setHits(null);
            setError(translateCommandError(e));
          }
        })
        .finally(() => {
          if (!cancelled) setSearching(false);
        });
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query]);

  const name = (media: string) => {
    const path = project?.media.find((m) => m.id === media)?.path ?? media;
    return path.split(/[\\/]/).pop() ?? path;
  };
  const rate = (media: string) => {
    const info = project?.media.find((m) => m.id === media)?.info;
    return info?.kind === "video" ? info.fps : { num: 30, den: 1 };
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-9 shrink-0 items-center border-b border-border px-2">
        <SearchField
          className="flex-1"
          label={t("search.placeholder")}
          value={query}
          onChange={setQuery}
        />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-1">
        {transcribed === 0 ? (
          <p className="p-4 text-center text-sm text-fg-muted">{t("search.noTranscript")}</p>
        ) : error != null ? (
          <p role="alert" className="p-4 text-center text-sm text-danger">
            {t("search.error", { error })}
          </p>
        ) : searching && (hits == null || hits.length === 0) ? (
          <p role="status" className="p-4 text-center text-sm text-fg-muted">
            {t("search.searching")}
          </p>
        ) : hits == null ? (
          <p className="p-4 text-center text-sm text-fg-muted">
            {t("search.hint", { count: transcribed })}
          </p>
        ) : hits.length === 0 ? (
          <p className="p-4 text-center text-sm text-fg-muted">{t("search.noResult")}</p>
        ) : (
          <ul
            aria-label={t("search.results", { count: hits.length })}
            aria-busy={searching}
            className={searching ? "opacity-60" : ""}
          >
            {hits.map((hit) => {
              const favorite = hitFavorite(project, hit) != null;
              return (
                <li
                  key={`${hit.media}-${hit.start}`}
                  className="group flex items-start gap-1 rounded-sm hover:bg-surface-raised"
                >
                  <button
                    type="button"
                    onClick={() => openPhrase(hit)}
                    className="flex min-w-0 flex-1 flex-col gap-0.5 px-2 py-1.5 text-left"
                  >
                    <span className="flex items-center gap-2 text-2xs text-fg-muted">
                      <span className="truncate">{name(hit.media)}</span>
                      <span className="tabular shrink-0">
                        {formatTimecode(flicksToSeconds(hit.start), rate(hit.media))}
                      </span>
                    </span>
                    <span className="line-clamp-2 text-sm text-fg">
                      {highlightParts(hit.text, query).map((part, i) =>
                        part.match ? (
                          // biome-ignore lint/suspicious/noArrayIndexKey: morceaux fixes d'un extrait
                          <mark key={i} className="rounded-sm bg-accent-tint text-fg">
                            {part.text}
                          </mark>
                        ) : (
                          part.text
                        ),
                      )}
                    </span>
                  </button>
                  <span className="mt-1 flex opacity-0 group-hover:opacity-100 focus-within:opacity-100">
                    <IconButton
                      icon={AppendIcon}
                      size="sm"
                      label={t("search.append")}
                      onClick={() => addPhrase(hit, "end", timelineStore.get().target)}
                    />
                    <IconButton
                      icon={InsertIcon}
                      size="sm"
                      label={t("search.insert")}
                      onClick={() => addPhrase(hit, "playhead", timelineStore.get().target)}
                    />
                  </span>
                  <IconButton
                    icon={StarIcon}
                    size="sm"
                    pressed={favorite}
                    label={t(favorite ? "search.unfavorite" : "search.favorite")}
                    className={`mt-1 mr-1 ${favorite ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100"}`}
                    onClick={() =>
                      void run(
                        favorite ? "history.unfavorite" : "history.favorite",
                        toggleHitFavoriteCommands(project, hit, query.trim()),
                      )
                    }
                  />
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}
