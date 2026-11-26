import * as RadixDialog from "@radix-ui/react-dialog";
import { m, useReducedMotion } from "motion/react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import {
  PREF_SECTIONS,
  type PrefDef,
  type PrefSection,
  prefsStore,
  resetPrefs,
} from "../../settings/prefs";
import { DUR, EASE_OUT } from "../../styles/motion";
import { aiSettingsOpen } from "../ai/agent";
import { normalize } from "../palette/categories";
import { Button, IconButton } from "../ui/Button";
import { CloseIcon, ResetIcon } from "../ui/icons";
import { SearchField } from "../ui/SearchField";
import { Applied, useApplied } from "./Applied";
import { BobSettings } from "./BobSettings";
import { GENERAL_EXTRA_KEYS, GeneralExtras } from "./GeneralExtras";
import { defsOf, PrefList, searchTextOf } from "./PrefRows";
import { ShortcutsSettings } from "./ShortcutsSettings";
import { closeSettings, openSettings, type SettingsSection, settingsStore } from "./settingsStore";

/** Ordre des rubriques : celles des définitions, les Raccourcis juste avant Bob et Avancé. */
const ORDER: SettingsSection[] = [
  ...PREF_SECTIONS.filter((s) => s !== "agent" && s !== "advanced"),
  "shortcuts",
  "agent",
  "advanced",
];

function hasContent(section: SettingsSection): boolean {
  if (section === "general" || section === "shortcuts" || section === "agent") return true;
  return defsOf(section).length > 0;
}

/**
 * Fenêtre Réglages (⌘, , R-1) : une seule porte pour tout ce qui se règle. Les rubriques viennent
 * de `PREF_SECTIONS` ; leur contenu est dessiné d'après les définitions (`PrefRows`), donc un
 * réglage ajouté par un lot y apparaît seul. Langue, thème, mises à jour et animation d'export
 * (`GeneralExtras`), Raccourcis et Bob (ex-réglages de l'IA) ont leur écran. La recherche filtre
 * tous les réglages à la fois.
 */
export function SettingsWindow() {
  const { t } = useTranslation();
  const { open, section } = useStore(settingsStore);
  const ai = useStore(aiSettingsOpen);
  const [query, setQuery] = useState("");

  // Les anciens appels « réglages de l'IA » ouvrent la rubrique Bob.
  useEffect(() => {
    if (!ai) return;
    openSettings("agent");
    aiSettingsOpen.set(false);
  }, [ai]);

  const close = () => {
    closeSettings();
    setQuery("");
  };

  return (
    <RadixDialog.Root open={open} onOpenChange={(next) => !next && close()}>
      <RadixDialog.Portal>
        <RadixDialog.Overlay className="scrim-fade fixed inset-0 z-50 bg-scrim" />
        <RadixDialog.Content
          aria-describedby={undefined}
          className="dialog-in film-glow fixed top-1/2 left-1/2 z-50 flex h-[min(640px,85dvh)] w-[min(860px,94vw)] -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-xl bg-overlay shadow-[var(--shadow-float)]"
        >
          <Nav section={section} query={query} onQuery={setQuery} />
          <div className="flex min-w-0 flex-1 flex-col">
            <header className="flex h-12 shrink-0 items-center gap-2 border-b border-border pr-2 pl-5">
              <RadixDialog.Title className="flex-1 truncate text-md font-semibold">
                {query.trim() ? t("settings.results") : t(`settings.sections.${section}`)}
              </RadixDialog.Title>
              {!query.trim() && section !== "shortcuts" && section !== "agent" && (
                <ResetSection section={section} />
              )}
              <IconButton icon={CloseIcon} label={t("dialogs.close")} onClick={close} />
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto px-5 py-3 [scrollbar-gutter:stable]">
              {query.trim() ? (
                <Results query={query} />
              ) : (
                <SectionBody key={section} section={section} />
              )}
            </div>
          </div>
        </RadixDialog.Content>
      </RadixDialog.Portal>
    </RadixDialog.Root>
  );
}

/** Colonne de gauche : recherche et rubriques, avec une pastille qui glisse sous la rubrique active. */
function Nav({
  section,
  query,
  onQuery,
}: {
  section: SettingsSection;
  query: string;
  onQuery: (value: string) => void;
}) {
  const { t } = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const pill = useRef<HTMLSpanElement>(null);
  const placed = useRef(false);
  const sections = ORDER.filter(hasContent);

  // Seule la translation verticale est animée ; la première position n'est pas animée.
  // biome-ignore lint/correctness/useExhaustiveDependencies: la rubrique active déclenche la mesure
  useLayoutEffect(() => {
    const target = list.current?.querySelector<HTMLElement>('[aria-current="page"]');
    const element = pill.current;
    if (!element) return;
    if (!target || query.trim()) {
      element.style.opacity = "0";
      return;
    }
    element.style.opacity = "1";
    element.style.height = `${target.offsetHeight}px`;
    element.style.transform = `translateY(${target.offsetTop}px)`;
    if (!placed.current) {
      element.style.transition = "none";
      requestAnimationFrame(() => {
        element.style.transition = "";
        placed.current = true;
      });
    }
  }, [section, query]);

  return (
    <nav
      aria-label={t("settings.title")}
      className="flex w-56 shrink-0 flex-col gap-2 border-r border-border bg-surface p-3"
    >
      <SearchField label={t("settings.search")} value={query} onChange={onQuery} />
      <div ref={list} className="relative flex flex-col gap-0.5">
        <span
          ref={pill}
          aria-hidden
          className="pointer-events-none absolute inset-x-0 top-0 rounded-md bg-pressed opacity-0 transition-transform duration-(--dur-spring-panel) ease-(--spring-panel)"
        />
        {sections.map((id) => (
          <button
            key={id}
            type="button"
            aria-current={section === id && !query.trim() ? "page" : undefined}
            onClick={() => {
              onQuery("");
              openSettings(id);
            }}
            className={`relative flex h-8 items-center rounded-md px-2.5 text-left text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) ${
              section === id && !query.trim() ? "text-fg" : "text-fg-muted hover:text-fg"
            }`}
          >
            {t(`settings.sections.${id}`)}
          </button>
        ))}
      </div>
    </nav>
  );
}

/** Changer de rubrique : le contenu apparaît en fondu avec un très léger glissement, jamais un saut. */
function SectionBody({ section }: { section: SettingsSection }) {
  const reduced = useReducedMotion() ?? false;
  return (
    <m.div
      initial={reduced ? { opacity: 0 } : { opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: DUR.base, ease: EASE_OUT }}
    >
      {section === "shortcuts" ? (
        <ShortcutsSettings />
      ) : section === "agent" ? (
        <BobBody />
      ) : (
        <>
          {section === "general" && <GeneralExtras show={() => true} />}
          <PrefList defs={defsOf(section)} idPrefix={section} />
        </>
      )}
    </m.div>
  );
}

function BobBody() {
  return (
    <>
      <PrefList defs={defsOf("agent")} idPrefix="agent" />
      <div className="pt-2">
        <BobSettings />
      </div>
    </>
  );
}

/** « Rétablir » une rubrique : visible seulement si un réglage a quitté son défaut. */
function ResetSection({ section }: { section: PrefSection }) {
  const { t } = useTranslation();
  const values = useStore(prefsStore);
  const [done, flash] = useApplied();
  const changed = defsOf(section).some((def) => values[def.key] !== def.default);
  return (
    <>
      <Applied shown={done} />
      {changed && (
        <Button
          variant="ghost"
          icon={ResetIcon}
          onClick={() => {
            resetPrefs(section);
            flash();
          }}
        >
          {t("settings.reset")}
        </Button>
      )}
    </>
  );
}

/** Résultats de la recherche : réglages de toutes les rubriques, groupés par rubrique. */
function Results({ query }: { query: string }) {
  const { t } = useTranslation();
  const q = normalize(query).trim();
  const groups = useMemo(() => {
    const matches = (text: string) => normalize(text).includes(q);
    return ORDER.map((id) => ({
      id,
      defs: (id === "shortcuts" || id === "agent" ? [] : defsOf(id)).filter((def: PrefDef) =>
        matches(searchTextOf(def)),
      ),
    })).filter((group) => group.defs.length > 0);
  }, [q]);
  const extras = GENERAL_EXTRA_KEYS.filter((key) => normalize(tk(key)).includes(q));
  if (groups.length === 0 && extras.length === 0) {
    return <p className="py-8 text-center text-sm text-fg-muted">{t("settings.noResult")}</p>;
  }
  return (
    <div className="flex flex-col gap-3">
      {extras.length > 0 && (
        <section>
          <h3 className="pb-1 text-2xs font-medium text-fg-subtle">
            {t("settings.sections.general")}
          </h3>
          <GeneralExtras show={(key) => extras.some((k) => k === key)} />
        </section>
      )}
      {groups.map((group) => (
        <section key={group.id}>
          <h3 className="pb-1 text-2xs font-medium text-fg-subtle">
            {t(`settings.sections.${group.id}`)}
          </h3>
          <PrefList defs={group.defs} idPrefix={`search.${group.id}`} flat />
        </section>
      ))}
    </div>
  );
}
