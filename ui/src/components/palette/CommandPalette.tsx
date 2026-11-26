import * as Dialog from "@radix-ui/react-dialog";
import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
  type Action,
  actionLabel,
  actionsVersion,
  allActions,
  isEnabled,
  isHidden,
} from "../../actions/registry";
import { bindingsStore, formatCombo } from "../../actions/shortcuts";
import { paletteOpen, paletteSeed } from "../../actions/useAppActions";
import { tk } from "../../i18n";
import { setAgentCollapsed } from "../../layout/store";
import { useStore } from "../../lib/store";
import { useProject } from "../../project/useProject";
import { accountStore } from "../account/account";
import { agentDraft, agentStore, aiSettingsStore, cancelAgent } from "../ai/agent";
import { agentAccess } from "../ai/agentAccess";
import { sendToAgent } from "../ai/conversation";
import { Button } from "../ui/Button";
import {
  CheckIcon,
  FilmIcon,
  type Icon,
  SearchIcon,
  SparklesIcon,
  TranscriptIcon,
} from "../ui/icons";
import { CATEGORIES, type Category, categoryOf, iconOf, normalize, score } from "./categories";
import { RESULT_SOURCES, type SearchResult } from "./projectSearch";

type Entry = {
  action: Action;
  label: string;
  category: Category;
  icon: Icon;
  rank: number;
  /** Précision à droite à la place de la catégorie (média, minutage d'un mot). */
  detail?: string | undefined;
};

/** Un résultat de projet (média, mot) présenté comme une ligne d'action : Entrée le lance. */
function entryOf(result: SearchResult): Entry {
  return {
    action: { id: result.id, labelKey: "", group: "file", run: result.run },
    label: result.label,
    category: result.kind === "media" ? "media" : "text",
    icon: result.kind === "media" ? FilmIcon : TranscriptIcon,
    rank: 0,
    detail: result.detail,
  };
}
type Section = { title: string; entries: Entry[] };

/**
 * Palette de commandes (Ctrl/Cmd+K, knowledge/04 et 06). Deux usages dans le même champ :
 * 1. recherche instantanée dans toutes les actions du registre, sans IA : groupée par
 *    catégorie quand le champ est vide, classée par pertinence dès qu'on tape ;
 * 2. demande en langage naturel à l'agent, APRÈS les actions : Maj+Entrée, ou la ligne
 *    « Demander à Bobine » (Entrée quand aucune action ne correspond), envoie la phrase dans la
 *    conversation flottante ; Tab garde la demande dans la palette.
 */
export function CommandPalette() {
  const { t } = useTranslation();
  const open = useStore(paletteOpen);
  useStore(actionsVersion);
  const bindings = useStore(bindingsStore);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [ai, setAi] = useState(false);
  // Build sans compte ni fournisseur : ni mode IA ni « Demander à l'IA » (audit agent-5). Sans
  // connexion, la demande part : l'agent répond « connectez-vous » et propose la connexion.
  useStore(aiSettingsStore);
  useStore(accountStore);
  const agentAvailable = agentAccess() !== "none";
  const agent = useStore(agentStore);
  const draft = useStore(agentDraft);
  const highlightRef = useRef<HTMLDivElement>(null);
  const rowRefs = useRef<(HTMLButtonElement | null)[]>([]);
  // Le défilement suit le clavier, pas la souris (sinon la liste fuit sous le pointeur).
  const followKeyboard = useRef(false);

  useEffect(() => {
    const seed = paletteSeed.get();
    if (!open || !seed) return;
    setQuery(seed);
    paletteSeed.set("");
  }, [open]);

  // « Reformuler » : rouvre la palette en mode IA avec la demande précédente.
  useEffect(() => {
    if (!draft.open) return;
    setQuery(draft.text);
    setAi(true);
    paletteOpen.set(true);
    agentDraft.set({ open: false, text: "" });
  }, [draft]);

  // Résultats du projet : les rapides tout de suite, les lents (transcripts) après 250 ms sans frappe.
  const project = useProject();
  const [projectResults, setProjectResults] = useState<Partial<Record<string, SearchResult[]>>>({});
  useEffect(() => {
    const text = query.trim();
    if (!open || ai || text.length < 2) {
      setProjectResults({});
      return;
    }
    let cancelled = false;
    const quick: Partial<Record<string, SearchResult[]>> = {};
    for (const source of RESULT_SOURCES)
      if (source.sync) quick[source.kind] = source.sync(project, text);
    setProjectResults(quick);
    const timer = setTimeout(() => {
      for (const source of RESULT_SOURCES) {
        void source
          .later?.(project, text)
          .then((found) => {
            if (!cancelled) setProjectResults((current) => ({ ...current, [source.kind]: found }));
          })
          .catch(() => {
            // Une source qui échoue ne gêne pas les autres : sa section reste absente.
          });
      }
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query, open, ai, project]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `open` recalcule la liste à chaque ouverture (état courant des actions)
  const sections = useMemo((): Section[] => {
    const entries: Entry[] = [];
    for (const action of allActions()) {
      if (action.id === "view.palette" || isHidden(action.id)) continue;
      const label = actionLabel(action);
      const category = categoryOf(action);
      const categoryLabel = tk(`palette.categories.${category}`);
      const rank = score(query, label, `${action.id} ${categoryLabel}`);
      if (rank === null) continue;
      entries.push({ action, label, category, icon: iconOf(action), rank });
    }
    const byLabel = (a: Entry, b: Entry) => a.label.localeCompare(b.label);
    if (query.trim()) {
      entries.sort((a, b) => a.rank - b.rank || byLabel(a, b));
      const list: Section[] =
        entries.length > 0 ? [{ title: t("palette.bestResults"), entries }] : [];
      // Médias et mots des transcripts, APRÈS les actions (la palette complète les menus).
      for (const source of RESULT_SOURCES) {
        const found = projectResults[source.kind] ?? [];
        if (found.length > 0)
          list.push({ title: tk(source.titleKey), entries: found.map(entryOf) });
      }
      return list;
    }
    return CATEGORIES.map((category) => ({
      title: tk(`palette.categories.${category}`),
      // Ordre du registre, celui des menus : « Nouveau projet » avant « Dupliquer… ».
      entries: entries.filter((e) => e.category === category),
    })).filter((s) => s.entries.length > 0);
  }, [query, open, t, projectResults]);
  const results = useMemo(() => sections.flatMap((s) => s.entries), [sections]);
  // « Demander à l'IA » est la dernière ligne de la navigation, après les actions.
  const aiRow = query.trim() !== "" && agentAvailable;
  const rowCount = results.length + (aiRow ? 1 : 0);
  const listId = useId();
  const rowId = (i: number) => `${listId}-${i}`;

  // Surlignage qui glisse jusqu'à la ligne active (transform seulement), et défilement.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `results` change les lignes mesurées
  useLayoutEffect(() => {
    const row = rowRefs.current[index];
    const highlight = highlightRef.current;
    if (!highlight) return;
    if (!row) {
      highlight.style.opacity = "0";
      return;
    }
    highlight.style.opacity = "1";
    highlight.style.height = `${row.offsetHeight}px`;
    highlight.style.transform = `translateY(${row.offsetTop}px)`;
    if (followKeyboard.current) row.scrollIntoView({ block: "nearest" });
  }, [index, results, aiRow]);

  const close = () => {
    // Fermer pendant une demande l'annule.
    if (agentStore.get().running) cancelAgent();
    paletteOpen.set(false);
    setQuery("");
    setIndex(0);
    setAi(false);
  };

  const send = async () => {
    setAi(true);
    // La demande rejoint la conversation de l'agent (même fil, mêmes puces de contexte).
    if (await sendToAgent(query)) close();
  };

  // « Demander à Bobine » (Maj+Entrée, ou la ligne après les actions) : la phrase part dans la
  // conversation, qui s'ouvre en panneau flottant ; la palette se ferme sans rien annuler.
  const askBobine = () => {
    const text = query.trim();
    if (!text || !agentAvailable || agentStore.get().running) return;
    paletteOpen.set(false);
    setQuery("");
    setIndex(0);
    setAi(false);
    setAgentCollapsed(false);
    void sendToAgent(text);
  };

  const runAt = (i: number) => {
    const entry = results[i];
    if (!entry || !isEnabled(entry.action)) return;
    close();
    // Après la fermeture du dialog : l'action peut ouvrir un autre dialog (import…).
    requestAnimationFrame(() => entry.action.run());
  };

  const move = (delta: number) => {
    followKeyboard.current = true;
    setIndex((i) => Math.max(0, Math.min(rowCount - 1, i + delta)));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter" && e.shiftKey && !ai) {
      e.preventDefault();
      askBobine();
    } else if (e.key === "Tab") {
      e.preventDefault();
      if (agentAvailable) setAi((v) => !v);
    } else if (ai) {
      if (e.key === "Enter") {
        e.preventDefault();
        void send();
      }
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      move(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      move(-1);
    } else if (e.key === "PageDown") {
      e.preventDefault();
      move(8);
    } else if (e.key === "PageUp") {
      e.preventDefault();
      move(-8);
    } else if (e.key === "Enter") {
      e.preventDefault();
      // Ligne « Demander à Bobine » (seule ligne quand aucune action ne correspond) : vers l'agent.
      if (aiRow && index >= results.length) askBobine();
      else runAt(index);
    }
  };

  let row = -1;

  return (
    <Dialog.Root open={open} onOpenChange={(next) => (next ? paletteOpen.set(true) : close())}>
      <Dialog.Portal>
        {/* Aucune animation sur la palette (knowledge/12, --dur-instant) : elle est là tout de suite. */}
        <Dialog.Overlay className="fixed inset-0 z-50 bg-scrim" />
        <Dialog.Content
          aria-describedby={undefined}
          className="fixed top-[14%] left-1/2 z-50 flex max-h-[min(560px,70vh)] w-[min(640px,92vw)] -translate-x-1/2 flex-col overflow-hidden rounded-xl bg-overlay/95 shadow-[var(--shadow-float)] backdrop-blur-2xl backdrop-saturate-150"
        >
          <Dialog.Title className="sr-only">{t("palette.title")}</Dialog.Title>
          <div className="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4">
            {ai ? (
              <span className="ai-gradient flex size-6 shrink-0 items-center justify-center rounded-md text-white">
                <SparklesIcon size={14} aria-hidden />
              </span>
            ) : (
              <span className="flex size-6 shrink-0 items-center justify-center text-fg-muted">
                <SearchIcon size={18} aria-hidden />
              </span>
            )}
            <input
              // biome-ignore lint/a11y/noAutofocus: la palette s'ouvre pour qu'on tape aussitôt
              autoFocus
              aria-label={ai ? t("palette.aiPlaceholder") : t("palette.placeholder")}
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={!ai && rowCount > 0}
              aria-controls={listId}
              aria-activedescendant={!ai && index < rowCount ? rowId(index) : undefined}
              placeholder={ai ? t("palette.aiPlaceholder") : t("palette.placeholder")}
              readOnly={agent.running}
              className="min-w-0 flex-1 bg-transparent text-md font-medium text-fg outline-none placeholder:font-normal placeholder:text-fg-subtle"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setIndex(0);
                followKeyboard.current = true;
              }}
              onKeyDown={onKeyDown}
            />
          </div>
          {ai && (
            <div className="flex flex-col gap-2 px-4 py-3">
              {agent.running ? (
                <>
                  <div className="ai-gradient-running h-0.5 rounded-full" />
                  <div className="flex items-center gap-2">
                    <span className="flex-1 text-sm text-fg-muted">{t("palette.aiRunning")}</span>
                    <Button variant="ghost" onClick={cancelAgent}>
                      {t("dialogs.cancel")}
                    </Button>
                  </div>
                </>
              ) : (
                <p className="text-sm leading-relaxed text-fg-muted">{t("palette.aiHint")}</p>
              )}
            </div>
          )}
          <div
            className={`relative min-h-0 flex-1 scroll-py-2 overflow-y-auto px-2 pb-2 [scrollbar-gutter:stable] ${
              ai ? "hidden" : ""
            }`}
          >
            <div
              ref={highlightRef}
              aria-hidden
              className="pointer-events-none absolute top-0 right-2 left-2 rounded-lg bg-pressed opacity-0 transition-transform duration-(--dur-fast) ease-(--ease-out)"
            />
            <div id={listId} role="listbox" aria-label={t("palette.title")}>
              {sections.map((section, s) => (
                <div key={section.title} role="presentation">
                  <p
                    id={`${listId}-section-${s}`}
                    className="sticky top-0 z-20 bg-overlay/95 px-2.5 pt-3 pb-1.5 text-2xs font-medium text-fg-subtle backdrop-blur-xl"
                  >
                    {section.title}
                  </p>
                  {/* biome-ignore lint/a11y/useSemanticElements: groupe d'options d'une listbox (ARIA), pas un formulaire */}
                  <div role="group" aria-labelledby={`${listId}-section-${s}`}>
                    {section.entries.map((entry) => {
                      row += 1;
                      const i = row;
                      const { action, label } = entry;
                      const enabled = isEnabled(action);
                      const combo = bindings[action.id]?.[0];
                      const checked = action.checked?.();
                      const active = i === index;
                      const Glyph = entry.icon;
                      return (
                        <div key={action.id} role="presentation">
                          <button
                            ref={(el) => {
                              rowRefs.current[i] = el;
                            }}
                            type="button"
                            id={rowId(i)}
                            role="option"
                            aria-selected={active}
                            tabIndex={-1}
                            disabled={!enabled}
                            onMouseMove={() => {
                              if (index === i) return;
                              followKeyboard.current = false;
                              setIndex(i);
                            }}
                            onClick={() => runAt(i)}
                            className="relative z-10 flex h-10 w-full items-center rounded-lg px-2.5 text-left text-sm text-fg disabled:text-fg-subtle"
                          >
                            <span className="flex min-w-0 flex-1 items-center gap-3">
                              <span
                                className={`flex size-7 shrink-0 items-center justify-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) ${
                                  active ? "bg-accent text-white" : "bg-field text-fg-muted"
                                }`}
                              >
                                <Glyph size={14} aria-hidden />
                              </span>
                              <span className="min-w-0 flex-1 truncate">
                                <Highlighted text={label} query={query} />
                              </span>
                              {query.trim() && (
                                <span className="max-w-40 shrink-0 truncate text-2xs text-fg-subtle">
                                  {entry.detail ?? tk(`palette.categories.${entry.category}`)}
                                </span>
                              )}
                              {checked !== undefined && (
                                <State on={checked} toggle={action.toggle ?? false} />
                              )}
                              {combo && <kbd className="kbd shrink-0">{formatCombo(combo)}</kbd>}
                            </span>
                          </button>
                        </div>
                      );
                    })}
                  </div>
                </div>
              ))}
              {aiRow && (
                <div className="pt-2" role="presentation">
                  <button
                    ref={(el) => {
                      rowRefs.current[results.length] = el;
                    }}
                    type="button"
                    id={rowId(results.length)}
                    role="option"
                    aria-selected={index === results.length}
                    tabIndex={-1}
                    onMouseMove={() => {
                      if (index === results.length) return;
                      followKeyboard.current = false;
                      setIndex(results.length);
                    }}
                    onClick={askBobine}
                    className="relative z-10 flex h-10 w-full items-center gap-3 rounded-lg px-2.5 text-left text-sm text-fg"
                  >
                    <span className="ai-gradient flex size-7 shrink-0 items-center justify-center rounded-md text-white">
                      <SparklesIcon size={14} aria-hidden />
                    </span>
                    <span className="min-w-0 flex-1 truncate">
                      {t("palette.askAi", { query: query.trim() })}
                    </span>
                    <kbd className="kbd shrink-0">{results.length === 0 ? "↵" : "⇧↵"}</kbd>
                  </button>
                </div>
              )}
              {results.length === 0 && (!query.trim() || !agentAvailable) && (
                <p className="p-6 text-center text-sm text-fg-muted">{t("palette.noResult")}</p>
              )}
            </div>
          </div>
          <footer className="flex h-9 shrink-0 items-center gap-4 border-t border-border px-4 text-2xs text-fg-subtle">
            <Hint keys={["↑", "↓"]}>{t("palette.hints.navigate")}</Hint>
            <Hint keys={["↵"]}>{t("palette.hints.run")}</Hint>
            {agentAvailable && <Hint keys={["⇧", "↵"]}>{t("palette.hints.askBobine")}</Hint>}
            <Hint keys={["Tab"]}>{t("palette.hints.ai")}</Hint>
            <span className="flex-1" />
            <Hint keys={["Esc"]}>{t("palette.hints.close")}</Hint>
          </footer>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Libellé avec la partie trouvée mise en avant (premier mot de la recherche). */
function Highlighted({ text, query }: { text: string; query: string }) {
  const word = normalize(query).trim().split(/\s+/)[0] ?? "";
  // `normalize` garde une lettre par lettre d'un texte NFC : les positions se correspondent.
  const at = word ? normalize(text).indexOf(word) : -1;
  if (at < 0) return <span className="text-fg">{text}</span>;
  return (
    <span className="text-fg-muted">
      {text.slice(0, at)}
      <span className="font-semibold text-fg">{text.slice(at, at + word.length)}</span>
      {text.slice(at + word.length)}
    </span>
  );
}

/** État d'une action cochable : interrupteur pour un réglage, coche pour un choix. */
function State({ on, toggle }: { on: boolean; toggle: boolean }) {
  const { t } = useTranslation();
  if (!toggle) {
    return on ? (
      <span role="img" aria-label={t("palette.active")} className="check-pop flex text-accent">
        <CheckIcon size={14} aria-hidden />
      </span>
    ) : null;
  }
  return (
    <>
      {on && <span className="sr-only">{t("palette.active")}</span>}
      <span
        aria-hidden
        className={`flex h-4 w-7 shrink-0 items-center rounded-full p-0.5 ${
          on ? "bg-accent" : "bg-field-hover"
        }`}
      >
        <span className={`size-3 rounded-full bg-white ${on ? "translate-x-3" : ""}`} />
      </span>
    </>
  );
}

function Hint({ keys, children }: { keys: string[]; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1.5">
      {keys.map((k) => (
        <kbd key={k} className="kbd">
          {k}
        </kbd>
      ))}
      {children}
    </span>
  );
}
