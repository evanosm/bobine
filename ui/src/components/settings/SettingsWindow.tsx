import * as RadixDialog from "@radix-ui/react-dialog";
import { m, useReducedMotion } from "motion/react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import {
  PREF_SECTIONS,
  type PrefDef,
  type PrefGroup,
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
import { BrandSettings } from "./BrandSettings";
import {
  EXTRA_KEYS,
  ExportAnimationLine,
  type ExtraKey,
  ExtraResults,
  LanguageLine,
  UpdateLines,
} from "./GeneralExtras";
import { defsOf, groupsOf, PrefGroupBlock, PrefGroups, PrefList, searchTextOf } from "./PrefRows";
import { ShortcutsSettings } from "./ShortcutsSettings";
import { closeSettings, openSettings, type SettingsSection, settingsStore } from "./settingsStore";
import { ThemePicker } from "./ThemePicker";

/** Ordre des rubriques : celles des définitions, la Marque et les Raccourcis juste avant Bob. */
const ORDER: SettingsSection[] = [
  ...PREF_SECTIONS.filter((s) => s !== "agent"),
  "brand",
  "shortcuts",
  "agent",
];

function hasContent(section: SettingsSection): boolean {
  if (section === "shortcuts" || section === "agent" || section === "brand") return true;
  if (Object.values(EXTRA_KEYS).some((s) => s === section)) return true;
  return defsOf(section).length > 0;
}

/**
 * Fenêtre Réglages (⌘, , R-1) : une seule porte pour tout ce qui se règle. Les rubriques viennent
 * de `PREF_SECTIONS`, chacune rangée en groupes titrés (`PREF_GROUPS`) dessinés d'après les
 * définitions (`PrefRows`) : un réglage ajouté par un lot y apparaît seul. Langue et mises à jour
 * (Général), thème et animation d'export (Apparence) viennent de `GeneralExtras`. Raccourcis et Bob
 * ont leur écran. La recherche filtre tous les réglages à la fois.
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
          className="dialog-in film-glow fixed top-1/2 left-1/2 z-50 flex h-[min(640px,85dvh)] w-[min(860px,94vw)] -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-xl glass shadow-[var(--shadow-float)]"
        >
          <Nav section={section} query={query} onQuery={setQuery} />
          <div className="flex min-w-0 flex-1 flex-col">
            <header className="flex h-12 shrink-0 items-center gap-2 border-b border-border pr-2 pl-5">
              <RadixDialog.Title className="flex-1 truncate text-md font-semibold">
                {query.trim() ? t("settings.results") : t(`settings.sections.${section}`)}
              </RadixDialog.Title>
              {!query.trim() &&
                section !== "shortcuts" &&
                section !== "agent" &&
                section !== "brand" && <ResetSection section={section} />}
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
      className="flex w-56 shrink-0 flex-col gap-2 border-r border-border bg-surface/50 p-3"
    >
      <SearchField label={t("settings.search")} value={query} onChange={onQuery} />
      <div ref={list} className="relative flex flex-col gap-0.5">
        <span
          ref={pill}
          aria-hidden
          className="pointer-events-none absolute inset-x-0 top-0 rounded-md bg-pressed opacity-0 transition-transform duration-(--dur-slide) ease-(--ease-out)"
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
      {section === "brand" ? (
        <BrandSettings />
      ) : section === "shortcuts" ? (
        <ShortcutsSettings />
      ) : (
        <div className="flex flex-col gap-5">
          <Body section={section} />
        </div>
      )}
    </m.div>
  );
}

function Body({ section }: { section: PrefSection }) {
  const { t } = useTranslation();
  const prefsOf = (group: PrefGroup) =>
    groupsOf(section).find((g) => g.group === group)?.defs ?? [];
  switch (section) {
    case "general":
      return (
        <>
          <LanguageLine />
          <PrefGroupBlock title={t("settings.groups.updates")}>
            <UpdateLines />
          </PrefGroupBlock>
          <PrefGroups section="general" titled />
        </>
      );
    case "appearance":
      return (
        <>
          <ThemePicker />
          <PrefGroupBlock title={t("settings.groups.interface")}>
            <PrefList defs={prefsOf("interface")} />
            <ExportAnimationLine />
          </PrefGroupBlock>
        </>
      );
    case "agent":
      return (
        <>
          <PrefGroups section="agent" />
          <BobSettings />
        </>
      );
    default:
      return <PrefGroups section={section} />;
  }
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
    const extraKeys = Object.keys(EXTRA_KEYS) as ExtraKey[];
    return PREF_SECTIONS.map((id) => ({
      id,
      extras: extraKeys.filter((key) => EXTRA_KEYS[key] === id && matches(tk(key))),
      defs: defsOf(id).filter((def: PrefDef) => matches(searchTextOf(def))),
    })).filter((group) => group.defs.length > 0 || group.extras.length > 0);
  }, [q]);
  if (groups.length === 0) {
    return <p className="py-8 text-center text-sm text-fg-muted">{t("settings.noResult")}</p>;
  }
  return (
    <div className="flex flex-col gap-5">
      {groups.map((group) => (
        <PrefGroupBlock key={group.id} title={t(`settings.sections.${group.id}`)}>
          {group.extras.length > 0 && <ExtraResults keys={group.extras} />}
          <PrefList defs={group.defs} />
        </PrefGroupBlock>
      ))}
    </div>
  );
}
