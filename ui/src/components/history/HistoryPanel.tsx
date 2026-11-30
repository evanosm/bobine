import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type HistoryEntry_Serialize } from "../../bindings";
import { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { useProject } from "../../project/useProject";
import { BobIcon, PluginIcon, UserIcon } from "../ui/icons";
import { scrollToShow, visibleRows } from "./window";

/** Hauteur d'une ligne (`h-7`) : la liste ne rend que les lignes visibles. */
const ROW = 28;
/** Délai de regroupement des relectures de l'historique. */
const HISTORY_REFRESH_MS = 100;

/**
 * Historique (knowledge/04) : chaque transaction avec son libellé et son origine
 * (utilisateur en gris, IA au dégradé du logo, knowledge/11). Un clic revient à cet état ;
 * les états suivants restent disponibles pour « refaire ».
 */
export function HistoryPanel() {
  const { t, i18n } = useTranslation();
  const project = useProject();
  const [entries, setEntries] = useState<HistoryEntry_Serialize[]>([]);
  const listRef = useRef<HTMLOListElement>(null);
  const [view, setView] = useState({ top: 0, height: 0 });

  // Relu à chaque changement du projet (transaction, annuler, refaire, retour).
  // Regroupé (100 ms) : un geste qui enchaîne des modifications ne lance qu'un appel, et une
  // réponse périmée n'écrase pas la plus récente.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `project` change à chaque étape d'historique
  useEffect(() => {
    let stale = false;
    const timer = setTimeout(() => {
      void commands
        .getHistory()
        .then((list) => {
          if (!stale) setEntries(list);
        })
        .catch(reportIpcError);
    }, HISTORY_REFRESH_MS);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [project]);

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const measure = () => setView({ top: el.scrollTop, height: el.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const currentIndex = entries.findIndex((e) => e.current);

  // On fait défiler jusqu'à l'état courant à chaque nouvelle liste.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `entries` est le déclencheur voulu
  useLayoutEffect(() => {
    const el = listRef.current;
    if (!el || currentIndex < 0) return;
    el.scrollTop = scrollToShow(currentIndex, el.scrollTop, el.clientHeight, ROW);
  }, [entries, currentIndex]);

  const { start, end } = visibleRows(view.top, view.height, entries.length, ROW);

  return (
    <ol
      ref={listRef}
      className="min-h-0 flex-1 overflow-y-auto px-1"
      // Lignes hors de l'écran remplacées par du vide : la barre de défilement reste juste.
      style={{
        paddingTop: start * ROW,
        paddingBottom: (entries.length - end) * ROW,
      }}
      aria-label={t("panels.history")}
      onScroll={(e) => {
        const el = e.currentTarget;
        setView({ top: el.scrollTop, height: el.clientHeight });
      }}
    >
      {entries.slice(start, end).map((entry, i) => {
        const index = start + i;
        const current = entry.current;
        const undone = index > currentIndex;
        // Les entrées créées côté Rust portent une clé de traduction, les autres un texte déjà traduit.
        const label =
          entry.label == null
            ? t("history.initial")
            : i18n.exists(entry.label)
              ? tk(entry.label)
              : entry.label;
        return (
          <li key={entry.snapshot}>
            <button
              type="button"
              aria-current={current ? "step" : undefined}
              onClick={() => void commands.goToHistory(entry.snapshot).catch(reportIpcError)}
              className={`no-press flex h-7 w-full items-center gap-2 rounded-sm px-2 text-left text-sm ${
                current
                  ? "bg-accent-subtle text-fg"
                  : undone
                    ? "text-fg-subtle hover:bg-surface-raised"
                    : "text-fg hover:bg-surface-raised"
              }`}
            >
              <OriginIcon origin={entry.origin} />
              <span className="flex-1 truncate" title={label}>
                {label}
              </span>
              {current && <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden />}
            </button>
          </li>
        );
      })}
    </ol>
  );
}

function OriginIcon({ origin }: { origin: HistoryEntry_Serialize["origin"] }) {
  const { t } = useTranslation();
  if (origin === "ai") {
    // Le dégradé du logo marque tout ce qui vient de l'IA.
    return (
      <span
        title={t("history.originAi")}
        className="ai-gradient flex h-4 w-4 items-center justify-center rounded-sm text-white"
      >
        <BobIcon size={12} aria-hidden />
      </span>
    );
  }
  if (origin === "plugin") {
    return (
      <PluginIcon size={14} className="text-fg-muted" aria-label={t("history.originPlugin")} />
    );
  }
  return <UserIcon size={14} className="text-fg-muted" aria-label={t("history.originUser")} />;
}
