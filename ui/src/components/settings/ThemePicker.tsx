import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Theme as ExtensionTheme, Listing } from "../../bindings";
import {
  activeThemeId,
  chooseTheme,
  extensionsStore,
  fetchFromMarketplace,
  installedThemes,
  loadMarketplaceThemes,
  localizedName,
  marketplaceThemesStore,
  themeTokensStore,
} from "../../extensions/extensions";
import { findThemes } from "../../extensions/themeActions";
import { swatchOf } from "../../extensions/themePalette";
import { useStore } from "../../lib/store";
import {
  type ResolvedTheme,
  resolvedThemeStore,
  setTheme,
  THEMES,
  themeStore,
} from "../../styles/theme";
import { CheckIcon, DownloadIcon, SearchIcon } from "../ui/icons";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";
import { Segmented } from "../ui/Segmented";
import { Applied, useApplied } from "./Applied";

/**
 * LE sélecteur de thème (Réglages > Général) : le mode (sombre, clair, système) et la palette
 * ensemble. Chaque palette est une vignette peinte avec SES couleurs dans le mode résolu
 * (`swatchOf`, tirées des tokens), choix exclusif au clavier (groupe radio), appliqué tout de
 * suite. La palette (Ctrl+K) propose les mêmes choix (`extensions/themeActions.ts`).
 */
export function ThemePicker() {
  const { t } = useTranslation();
  const mode = useStore(themeStore);
  const resolved = useStore(resolvedThemeStore);
  const list = useStore(extensionsStore);
  const tokens = useStore(themeTokensStore);
  const market = useStore(marketplaceThemesStore);
  const [applied, flash] = useApplied();

  useEffect(() => {
    void loadMarketplaceThemes();
  }, []);

  const active = activeThemeId(list);
  const themes = installedThemes(list);
  const choices: { id: string | null; name: string; theme: ExtensionTheme | null }[] = [
    { id: null, name: t("settings.theme.bobine"), theme: null },
    ...themes.map((view) => ({
      id: view.extension.id,
      name: localizedName(view.extension.name),
      theme: tokens[view.extension.id] ?? null,
    })),
  ];
  const installedIds = new Set(list.map((e) => e.extension.id));
  const toInstall = (market ?? []).filter((item) => item.supported && !installedIds.has(item.id));
  const pick = (id: string | null) => {
    void chooseTheme(id);
    flash();
  };

  return (
    <div className="flex flex-col gap-3 py-1">
      <div className="flex min-h-8 items-center gap-3">
        <span className="min-w-0 flex-1 text-sm text-fg">{t("settings.general.theme")}</span>
        <Segmented
          label={t("settings.general.theme")}
          value={mode}
          options={THEMES.map((option) => ({
            value: option,
            label: t(`settings.theme.${option}`),
          }))}
          onChange={(next) => {
            setTheme(next);
            flash();
          }}
        />
        <Applied shown={applied} />
      </div>
      <div
        role="radiogroup"
        aria-label={t("settings.theme.palette")}
        onKeyDown={radioKeyDown}
        className="grid grid-cols-[repeat(auto-fill,minmax(7.5rem,1fr))] gap-x-3 gap-y-4"
      >
        {choices.map((choice, i) => (
          <PaletteThumb
            key={choice.id ?? "bobine"}
            name={choice.name}
            theme={choice.theme}
            bobine={choice.id === null}
            mode={resolved}
            selected={active === choice.id}
            tabIndex={radioTabIndex(active === choice.id, true, i === 0)}
            onPick={() => pick(choice.id)}
          />
        ))}
      </div>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(7.5rem,1fr))] gap-x-3 gap-y-4">
        {toInstall.map((item) => (
          <InstallThumb key={item.id} item={item} />
        ))}
        <button
          type="button"
          onClick={findThemes}
          className="press group flex flex-col gap-1.5 text-left"
        >
          <span className="flex aspect-[16/10] w-full items-center justify-center rounded-lg border border-dashed border-border-strong text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) group-hover:border-fg-subtle group-hover:text-fg">
            <SearchIcon size={20} aria-hidden />
          </span>
          <span className="text-xs text-fg-muted group-hover:text-fg">
            {t("actions.theme.find")}
          </span>
        </button>
      </div>
      <p className="max-w-[52ch] text-2xs text-fg-subtle">{t("settings.theme.hint")}</p>
    </div>
  );
}

/** Une palette en miniature : le fond, un panneau, deux lignes de texte et le bouton principal. */
function PaletteThumb({
  name,
  theme,
  bobine,
  mode,
  selected,
  tabIndex,
  onPick,
}: {
  name: string;
  /** Tokens du thème ; `null` pour Bobine, ou tant qu'ils ne sont pas lus. */
  theme: ExtensionTheme | null;
  bobine: boolean;
  mode: ResolvedTheme;
  selected: boolean;
  tabIndex: 0 | -1;
  onPick: () => void;
}) {
  const ready = bobine || theme !== null;
  const s = swatchOf(theme, mode);
  return (
    // biome-ignore lint/a11y/useSemanticElements: vignette dessinée, rôle radio explicite
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      tabIndex={tabIndex}
      onClick={onPick}
      className="press group flex flex-col gap-1.5 text-left"
    >
      <span
        className={`relative block aspect-[16/10] w-full overflow-hidden rounded-lg outline-offset-2 ${
          selected ? "outline-2 outline-accent" : "outline-1 -outline-offset-1 outline-border"
        }`}
        style={{ background: ready ? s.bg : "var(--color-surface-raised)" }}
      >
        <span
          aria-hidden
          className={`absolute inset-x-[12%] top-[18%] bottom-0 flex flex-col gap-[7%] rounded-t-md p-[9%] transition-[opacity,transform] duration-(--dur-base) ease-(--ease-out) group-hover:-translate-y-0.5 ${
            ready ? "opacity-100" : "opacity-0"
          }`}
          style={{ background: s.surface }}
        >
          <span className="h-1.5 w-3/5 rounded-full" style={{ background: s.fg }} />
          <span className="h-1.5 w-2/5 rounded-full" style={{ background: s.muted }} />
          <span
            className="mt-auto h-2.5 w-2/5 self-end rounded-full"
            style={{ background: s.accent }}
          />
        </span>
      </span>
      <span
        className={`flex items-center gap-1 text-xs ${selected ? "font-medium text-fg" : "text-fg-muted group-hover:text-fg"}`}
      >
        <span className="truncate">{name}</span>
        {selected && <CheckIcon size={12} className="check-pop shrink-0 text-accent" aria-hidden />}
      </span>
    </button>
  );
}

/** Un thème du catalogue pas encore installé : « Installer » passe par le dialogue d'installation. */
function InstallThumb({ item }: { item: Listing }) {
  const { t } = useTranslation();
  const name = localizedName(item.name);
  return (
    <button
      type="button"
      onClick={() => void fetchFromMarketplace(item.id, item.version)}
      aria-label={t("settings.theme.install", { name })}
      className="press group fade-in flex flex-col gap-1.5 text-left"
    >
      <span className="flex aspect-[16/10] w-full flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border-strong text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) group-hover:border-fg-subtle group-hover:text-fg">
        <DownloadIcon size={20} aria-hidden />
        <span className="text-2xs">{t("extensions.browse.install")}</span>
      </span>
      <span className="truncate text-xs text-fg-muted group-hover:text-fg">{name}</span>
    </button>
  );
}
