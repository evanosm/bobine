import { useTranslation } from "react-i18next";
import type {
  BrowserView_Serialize as BrowserView,
  Crumb,
  FileKind,
  SortKey,
} from "../../bindings";
import { hasFilter } from "../../browser/sortFilter";
import { TAG_COLORS, tagColor } from "../../browser/store";
import { tk } from "../../i18n";
import { IconButton } from "../ui/Button";
import {
  ChevronRightIcon,
  ChevronUpIcon,
  FilterIcon,
  FolderIcon,
  GridIcon,
  ListIcon,
  RefreshIcon,
  SortIcon,
} from "../ui/icons";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  MenuTrigger,
  SubMenu,
} from "../ui/Menu";
import { SearchField } from "../ui/SearchField";

const SORT_KEYS: SortKey[] = ["name", "kind", "duration", "size", "modified", "added"];
const KINDS: FileKind[] = ["video", "audio", "image", "other"];
/** Durées proposées au filtre (ms) : les bruitages font souvent moins de 2 s. */
const DURATIONS = [1000, 2000, 5000, 30_000, 120_000];

/** Fil d'Ariane : la racine porte le nom de l'emplacement, chaque dossier est cliquable. */
export function Breadcrumb({
  crumbs,
  rootName,
  onNavigate,
  onUp,
  onReload,
}: {
  crumbs: Crumb[];
  rootName: string;
  onNavigate: (path: string) => void;
  onUp: (() => void) | null;
  onReload: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex h-8 shrink-0 items-center gap-0.5 px-1.5">
      <IconButton
        icon={ChevronUpIcon}
        size="sm"
        label={t("browser.up")}
        disabled={!onUp}
        onClick={() => onUp?.()}
      />
      <nav aria-label={t("browser.breadcrumb")} className="flex min-w-0 flex-1 items-center">
        <ol className="flex min-w-0 items-center">
          {crumbs.map((crumb, i) => {
            const last = i === crumbs.length - 1;
            const name = i === 0 ? rootName : crumb.name;
            return (
              <li
                key={crumb.path}
                // Les dossiers du milieu cèdent la place en premier quand c'est étroit.
                className={`flex items-center ${last || i === 0 ? "min-w-0 shrink" : "min-w-0 shrink-[4]"}`}
              >
                {i > 0 && (
                  <ChevronRightIcon size={12} className="shrink-0 text-fg-subtle" aria-hidden />
                )}
                <button
                  type="button"
                  aria-current={last ? "location" : undefined}
                  onClick={() => onNavigate(crumb.path)}
                  title={name}
                  className={`h-6 min-w-0 truncate rounded-sm px-1 text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover ${last ? "font-medium text-fg" : "text-fg-muted hover:text-fg"}`}
                >
                  {name}
                </button>
              </li>
            );
          })}
        </ol>
      </nav>
      <IconButton icon={RefreshIcon} size="sm" label={t("browser.reload")} onClick={onReload} />
    </div>
  );
}

export function BrowserToolbar({
  view,
  query,
  onQuery,
  onView,
}: {
  view: BrowserView;
  query: string;
  onQuery: (query: string) => void;
  onView: (patch: Partial<BrowserView>) => void;
}) {
  const { t } = useTranslation();
  const toggleKind = (kind: FileKind) =>
    onView({
      kinds: view.kinds.includes(kind)
        ? view.kinds.filter((k) => k !== kind)
        : [...view.kinds, kind],
    });
  const filtered = hasFilter(view);

  return (
    <div className="flex h-9 shrink-0 items-center gap-1 border-b border-border px-1.5">
      <SearchField
        className="min-w-16 flex-1"
        label={view.recursive ? t("browser.searchDeep") : t("browser.search")}
        value={query}
        onChange={onQuery}
      />
      <IconButton
        icon={FolderIcon}
        label={t("browser.recursive")}
        pressed={view.recursive}
        onClick={() => onView({ recursive: !view.recursive })}
      />
      <Menu>
        <MenuTrigger asChild>
          <IconButton icon={FilterIcon} label={t("browser.filters")} pressed={filtered} />
        </MenuTrigger>
        <MenuContent align="end">
          <MenuLabel>{t("browser.filterKind")}</MenuLabel>
          {KINDS.map((kind) => (
            <MenuItem
              key={kind}
              toggle
              checked={view.kinds.includes(kind)}
              onSelect={() => toggleKind(kind)}
            >
              {tk(`browser.kinds.${kind}`)}
            </MenuItem>
          ))}
          <MenuSeparator />
          <SubMenu
            label={
              view.max_duration_ms == null
                ? t("browser.durationAny")
                : t("browser.durationUnder", { seconds: view.max_duration_ms / 1000 })
            }
          >
            <MenuItem
              checked={view.max_duration_ms == null}
              onSelect={() => onView({ max_duration_ms: null })}
            >
              {t("browser.durationAny")}
            </MenuItem>
            {DURATIONS.map((ms) => (
              <MenuItem
                key={ms}
                checked={view.max_duration_ms === ms}
                onSelect={() => onView({ max_duration_ms: ms })}
              >
                {t("browser.durationUnder", { seconds: ms / 1000 })}
              </MenuItem>
            ))}
          </SubMenu>
          <MenuItem
            toggle
            checked={view.favorites_only}
            onSelect={() => onView({ favorites_only: !view.favorites_only })}
          >
            {t("browser.favoritesOnly")}
          </MenuItem>
          <SubMenu label={view.label ? tk(`browser.colors.${view.label}`) : t("browser.labelAny")}>
            <MenuItem checked={view.label == null} onSelect={() => onView({ label: null })}>
              {t("browser.labelAny")}
            </MenuItem>
            {TAG_COLORS.map((color) => (
              <MenuItem
                key={color}
                checked={view.label === color}
                onSelect={() => onView({ label: color })}
              >
                <span className="flex items-center gap-2">
                  <span
                    aria-hidden
                    className="size-2.5 rounded-full"
                    style={{ backgroundColor: tagColor(color) }}
                  />
                  {tk(`browser.colors.${color}`)}
                </span>
              </MenuItem>
            ))}
          </SubMenu>
          <MenuSeparator />
          <MenuItem
            disabled={!filtered}
            onSelect={() =>
              onView({ kinds: [], max_duration_ms: null, favorites_only: false, label: null })
            }
          >
            {t("browser.clearFilters")}
          </MenuItem>
        </MenuContent>
      </Menu>
      <Menu>
        <MenuTrigger asChild>
          <IconButton icon={SortIcon} label={t("browser.sort")} />
        </MenuTrigger>
        <MenuContent align="end">
          <MenuLabel>{t("browser.sortBy")}</MenuLabel>
          {SORT_KEYS.map((key) => (
            <MenuItem key={key} checked={view.sort === key} onSelect={() => onView({ sort: key })}>
              {tk(`browser.columns.${key}`)}
            </MenuItem>
          ))}
          <MenuSeparator />
          <MenuItem checked={!view.descending} onSelect={() => onView({ descending: false })}>
            {t("browser.ascending")}
          </MenuItem>
          <MenuItem checked={view.descending} onSelect={() => onView({ descending: true })}>
            {t("browser.descending")}
          </MenuItem>
        </MenuContent>
      </Menu>
      <IconButton
        icon={view.layout === "grid" ? ListIcon : GridIcon}
        label={view.layout === "grid" ? t("browser.listView") : t("browser.gridView")}
        onClick={() => onView({ layout: view.layout === "grid" ? "list" : "grid" })}
      />
    </div>
  );
}
