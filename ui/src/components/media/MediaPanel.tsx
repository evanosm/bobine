import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { IS_MAC } from "../../actions/shortcuts";
import {
  commands,
  events,
  type MediaAsset,
  type MediaStatus,
  type TaskState,
} from "../../bindings";
import { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { createStore, useStore } from "../../lib/store";
import { listenSafe } from "../../lib/tauriEvent";
import * as editing from "../../project/editing";
import { importFolderWithDialog, importWithDialog } from "../../project/importFiles";
import { assetsVersion, thumbnail } from "../../project/mediaAssets";
import { hoverStore, openSource, rangesOf, toggleRange } from "../../project/source";
import { useProjectSelector } from "../../project/useProject";
import { usePref } from "../../settings/prefs";
import { mediaDragStore } from "../../state/mediaDrag";
import { selectMedia, useSelection } from "../../state/selection";
import { flicksToSeconds, formatTimecode } from "../../time";
import { askAgentAbout } from "../ai/askAbout";
import { aiStatusesStore, transcribe } from "../ai/models";
import { agentRefAttr } from "../ai/pick/picker";
import { TranscribeBadge } from "../ai/TranscribeStatus";
import { openDerush } from "../ai/useAgentActions";
import { baseName, matchMedia } from "../search/searchIndex";
import { Badge, Button, IconButton } from "../ui/Button";
import { ContextItem, ContextMenu, ContextSeparator } from "../ui/ContextMenu";
import {
  ChevronRightIcon,
  FilmIcon,
  FilterIcon,
  FolderAddIcon,
  FolderIcon,
  ImageIcon,
  MusicIcon,
  PlusIcon,
  ReelIcon,
  RejectIcon,
  SortIcon,
  StarIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import { relinkMedia, removeFromProject, revealMedia } from "./mediaActions";
import {
  defaultDescending,
  filterMedia,
  fullyRejected,
  groupByFolder,
  hasFilters,
  type KindFilter,
  MEDIA_SORTS,
  type MediaFilters,
  type MediaSort,
  mediaOfProject,
  menuFilterCount,
  NO_FILTERS,
  type Orientation,
  rangeIds,
  sortMedia,
  usedMediaKey,
} from "./mediaList";
import { useFlip } from "./useFlip";

/**
 * Réglages d'affichage du panneau, gardés pendant la session (le tri par défaut vient du
 * réglage). Rien de tout ça n'entre dans le projet.
 */
const sortChoice = createStore<MediaSort | null>(null);
const descendingChoice = createStore<boolean | null>(null);
/** Exportés pour le mode capture (`dev/captureSetup.ts`), état d’affichage seulement. */
export const filtersStore = createStore<MediaFilters>(NO_FILTERS);
export const groupedStore = createStore(false);

const KIND_FILTERS: readonly KindFilter[] = ["all", "video", "audio", "image"];
const ORIENTATIONS: readonly Orientation[] = ["landscape", "portrait", "square"];

/**
 * Panneau Médias (knowledge/04) : import de fichiers ou de dossiers, vue liste ou grille,
 * recherche par nom, badges d'état (proxy en cours, HDR, VFR, rotation, hors ligne). On glisse
 * un média vers la timeline (place libre : posé ; place prise : inséré, jamais d'écrasement), ou
 * `,` pour le poser à la tête de lecture sur la piste cible. Double-clic : ajout en fin de séquence.
 *
 * Dérush (V1) : en grand dans le layout Dérush, grille par défaut avec aperçu au survol (scrub
 * sur la vignette), badges favoris / rejet / points I/O. Un clic ouvre le média dans le moniteur
 * source.
 *
 * 0.3 : filtres cumulables (type, orientation, pas encore utilisés, favoris, rejetés) avec un
 * compteur, tris par date du fichier et résolution dans les deux sens, regroupement par dossier
 * d'origine (dérivé du chemin, groupes repliables).
 */
export function MediaPanel() {
  const { t } = useTranslation();
  // Les médias et la liste des médias posés seulement : déplacer un clip ne re-rend pas le panneau.
  const all = useProjectSelector(mediaOfProject);
  const usedKey = useProjectSelector(usedMediaKey);
  const selection = useSelection();
  const [query, setQuery] = useState("");
  // Tiroir Médias (Scène, 0.6.1) : les vignettes d'abord ; la liste reste au menu Affichage.
  const [mode, setMode] = useState<"list" | "grid">("grid");
  const filters = useStore(filtersStore);
  const grouped = useStore(groupedStore);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const statuses = useMediaStatuses();
  const offline = useOffline(all);
  const openOn = usePref<string>("media.openOn");
  const hoverPreview = usePref<boolean>("media.hoverPreview");
  const sortDefault = usePref<string>("media.sortDefault") as MediaSort;
  const sort = useStore(sortChoice) ?? sortDefault;
  const descending = useStore(descendingChoice) ?? defaultDescending(sort);
  const dates = useFileDates(sort === "date", all);
  const anchor = useRef<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const aiStatuses = useStore(aiStatusesStore);
  const transcripts = useTranscriptTexts(aiStatuses);
  const used = useMemo(() => new Set(usedKey ? usedKey.split("\n") : []), [usedKey]);
  // Deux médias de même nom (un rendu à côté de son original) : leur dossier les distingue.
  const folders = useMemo(() => {
    const byName = new Map<string, string[]>();
    for (const m of all) {
      const key = baseName(m.path).toLowerCase();
      byName.set(key, [...(byName.get(key) ?? []), m.id]);
    }
    const out = new Map<string, string>();
    for (const m of all) {
      if ((byName.get(baseName(m.path).toLowerCase())?.length ?? 0) > 1)
        out.set(m.id, parentFolder(m.path));
    }
    return out;
  }, [all]);

  // Recherche dans les noms, et dans les transcripts quand ils existent (knowledge/04), puis
  // filtres cumulés et tri.
  const items = useMemo(() => {
    const found = filterMedia(matchMedia(all, query, transcripts), filters, used);
    return sortMedia(found, sort, { descending, dates });
  }, [all, query, transcripts, filters, used, sort, descending, dates]);
  const groups = useMemo(() => (grouped ? groupByFolder(items, all) : null), [grouped, items, all]);
  // Ordre affiché (groupes repliés exclus) : flèches, Maj+clic, Cmd+A et glisser le suivent.
  const visible = groups ? groups.flatMap((g) => (collapsed.has(g.key) ? [] : g.items)) : items;
  // Tri et filtres : les vignettes glissent vers leur nouvelle place au lieu de sauter.
  useFlip(listRef, visible.map((m) => m.id).join("|"));

  const narrowed = hasFilters(filters) || query.trim() !== "";
  const activeFilters = menuFilterCount(filters);
  const setFilters = (change: Partial<MediaFilters>) =>
    filtersStore.set((current) => ({ ...current, ...change }));
  const clearFilters = () => {
    filtersStore.set(NO_FILTERS);
    setQuery("");
  };
  const chooseSort = (key: MediaSort) => {
    sortChoice.set(key);
    descendingChoice.set(defaultDescending(key));
  };
  const toggleGroup = (key: string) =>
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });

  const select = (asset: MediaAsset, how: "replace" | "toggle" | "range", opening = true) => {
    const ids = visible.map((m) => m.id);
    if (how === "range") {
      const range = rangeIds(ids, anchor.current ?? selection.media[0] ?? null, asset.id);
      selectMedia(range);
      return;
    }
    anchor.current = asset.id;
    selectMedia(
      how === "toggle"
        ? selection.media.includes(asset.id)
          ? selection.media.filter((id) => id !== asset.id)
          : [...selection.media, asset.id]
        : [asset.id],
    );
    // Le moniteur source s'ouvre dans TOUS les layouts (réglage : au clic ou au double-clic).
    if (how === "replace" && opening && openOn === "click" && asset.info) openSource(asset.id, 0);
  };

  const onItemKey = (asset: MediaAsset, e: KeyboardEvent<HTMLElement>) => {
    const index = visible.findIndex((m) => m.id === asset.id);
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      selectMedia(visible.map((m) => m.id));
      return;
    }
    const step =
      e.key === "ArrowDown" || (mode === "grid" && e.key === "ArrowRight")
        ? 1
        : e.key === "ArrowUp" || (mode === "grid" && e.key === "ArrowLeft")
          ? -1
          : 0;
    if (step !== 0) {
      e.preventDefault();
      const next = visible[Math.min(visible.length - 1, Math.max(0, index + step))];
      if (next) {
        selectMedia([next.id]);
        document.getElementById(`media-${next.id}`)?.focus();
      }
    } else if (e.key === "Enter") {
      e.preventDefault();
      editing.appendMedia(asset.id);
    }
  };

  const renderItems = (list: readonly MediaAsset[]) => (
    <div
      className={
        mode === "grid"
          ? "grid auto-rows-min grid-cols-[repeat(auto-fill,minmax(120px,1fr))] gap-1"
          : ""
      }
    >
      {list.map((asset) => (
        <MediaItem
          key={asset.id}
          asset={asset}
          mode={mode}
          status={statuses.get(asset.id)}
          offline={offline.has(asset.id)}
          used={used.has(asset.id)}
          folder={folders.get(asset.id)}
          selected={selection.media.includes(asset.id)}
          scrub={hoverPreview}
          openOnDoubleClick={openOn === "doubleClick"}
          selection={selection.media}
          onSelect={(how, open) => select(asset, how, open)}
          // Glisser un média de la sélection emporte toute la sélection, dans l'ordre du panneau.
          dragIds={() =>
            selection.media.includes(asset.id)
              ? visible.filter((m) => selection.media.includes(m.id)).map((m) => m.id)
              : [asset.id]
          }
          onKeyDown={(e) => onItemKey(asset, e)}
        />
      ))}
    </div>
  );

  return (
    // `data-media-drop` : des fichiers ou dossiers glissés depuis le panneau Fichiers (0.3)
    // s'importent ici.
    <div data-media-drop className="flex min-h-0 flex-1 flex-col">
      {/* Deux rangées (ambiance aérée) : les actions, puis la recherche sur toute la largeur, pour
        que « Rechercher » se lise en entier à la largeur par défaut du panneau. */}
      <div className="flex shrink-0 items-center gap-1 px-panel pt-2">
        <Button
          variant="secondary"
          icon={PlusIcon}
          onClick={() => void importWithDialog()}
          title={t("media.importHint")}
        >
          {t("media.import")}
        </Button>
        <IconButton
          icon={FolderAddIcon}
          label={t("media.importFolder")}
          actionId="file.importFolder"
          onClick={() => void importFolderWithDialog()}
        />
        <span className="flex-1" />
        {/* Dérush (lot D3) : ouvre le panneau des moments sur la sélection ou tous les médias. */}
        {all.length > 0 && (
          <Button variant="ghost" icon={ReelIcon} onClick={openDerush}>
            {t("media.derush")}
          </Button>
        )}
        {/* Tri, regroupement et vue dans un seul menu. */}
        <Menu>
          <MenuTrigger asChild>
            <IconButton icon={SortIcon} label={t("media.display")} />
          </MenuTrigger>
          <MenuContent align="end">
            <MenuLabel>{t("media.sort.label")}</MenuLabel>
            {MEDIA_SORTS.map((key) => (
              <MenuItem key={key} checked={sort === key} onSelect={() => chooseSort(key)}>
                {tk(`media.sort.${key}`)}
              </MenuItem>
            ))}
            <MenuSeparator />
            <MenuItem checked={!descending} onSelect={() => descendingChoice.set(false)}>
              {tk(`media.sort.ascending.${sort}`)}
            </MenuItem>
            <MenuItem checked={descending} onSelect={() => descendingChoice.set(true)}>
              {tk(`media.sort.descending.${sort}`)}
            </MenuItem>
            <MenuSeparator />
            <MenuItem checked={grouped} toggle onSelect={() => groupedStore.set(!grouped)}>
              {t("media.groupByFolder")}
            </MenuItem>
            <MenuSeparator />
            <MenuItem checked={mode === "list"} onSelect={() => setMode("list")}>
              {t("media.listView")}
            </MenuItem>
            <MenuItem checked={mode === "grid"} onSelect={() => setMode("grid")}>
              {t("media.gridView")}
            </MenuItem>
          </MenuContent>
        </Menu>
      </div>
      <div className="shrink-0 px-panel pt-2 pb-2">
        <SearchField
          className="w-full"
          label={t("media.search")}
          value={query}
          onChange={setQuery}
        />
      </div>

      {all.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
          <p className="text-md text-fg">{t("media.emptyTitle")}</p>
          <p className="max-w-60 text-sm text-fg-muted">{t("media.emptyHint")}</p>
          <div className="flex flex-wrap justify-center gap-2">
            <Button variant="primary" icon={PlusIcon} onClick={() => void importWithDialog()}>
              {t("media.import")}
            </Button>
            <Button
              variant="secondary"
              icon={FolderAddIcon}
              onClick={() => void importFolderWithDialog()}
            >
              {t("media.importFolder")}
            </Button>
          </div>
        </div>
      ) : (
        <>
          <div
            role="toolbar"
            aria-label={t("media.filters.label")}
            className="flex shrink-0 items-center gap-1 border-b border-border px-2 py-1.5"
          >
            <Segmented
              size="sm"
              label={t("media.filters.kind")}
              value={filters.kind}
              onChange={(kind) => setFilters({ kind })}
              options={KIND_FILTERS.map((value) => ({
                value,
                label: tk(`media.filters.kinds.${value}`),
              }))}
            />
            <Menu>
              <MenuTrigger asChild>
                <button
                  type="button"
                  aria-label={
                    activeFilters > 0
                      ? t("media.filters.active", { count: activeFilters })
                      : t("media.filters.label")
                  }
                  className={`ml-auto inline-flex h-6 shrink-0 items-center gap-1 rounded-md px-2 text-2xs transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg data-[state=open]:bg-pressed data-[state=open]:text-fg ${
                    activeFilters > 0 ? "bg-secondary-hover text-fg" : "text-fg-muted"
                  }`}
                >
                  <FilterIcon size={12} aria-hidden />
                  {t("media.filters.label")}
                  {activeFilters > 0 && <span className="tabular">{activeFilters}</span>}
                </button>
              </MenuTrigger>
              <MenuContent align="end">
                <MenuLabel>{t("media.filters.orientation")}</MenuLabel>
                <MenuItem
                  checked={filters.orientation === null}
                  onSelect={() => setFilters({ orientation: null })}
                >
                  {t("media.filters.orientations.all")}
                </MenuItem>
                {ORIENTATIONS.map((value) => (
                  <MenuItem
                    key={value}
                    checked={filters.orientation === value}
                    onSelect={() => setFilters({ orientation: value })}
                  >
                    {tk(`media.filters.orientations.${value}`)}
                  </MenuItem>
                ))}
                <MenuSeparator />
                <MenuItem
                  checked={filters.unused}
                  toggle
                  onSelect={() => setFilters({ unused: !filters.unused })}
                >
                  {t("media.filters.unused")}
                </MenuItem>
                <MenuItem
                  checked={filters.favorites}
                  toggle
                  onSelect={() => setFilters({ favorites: !filters.favorites })}
                >
                  {t("media.filters.favorites")}
                </MenuItem>
                <MenuItem
                  checked={filters.maybe}
                  toggle
                  onSelect={() => setFilters({ maybe: !filters.maybe })}
                >
                  {t("media.filters.maybe")}
                </MenuItem>
                <MenuItem
                  checked={filters.hideRejected}
                  toggle
                  onSelect={() => setFilters({ hideRejected: !filters.hideRejected })}
                >
                  {t("media.filters.hideRejected")}
                </MenuItem>
              </MenuContent>
            </Menu>
          </div>
          {narrowed && (
            <div className="flex h-7 shrink-0 items-center justify-between gap-2 px-3 text-2xs text-fg-muted">
              <span className="tabular" aria-live="polite">
                {t("media.filters.count", { count: items.length, total: all.length })}
              </span>
              <button
                type="button"
                onClick={clearFilters}
                className="rounded-sm px-1 text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
              >
                {t("media.filters.clear")}
              </button>
            </div>
          )}
          <div
            ref={listRef}
            role="listbox"
            aria-label={t("panels.media")}
            aria-multiselectable
            className="min-h-0 flex-1 overflow-y-auto p-1"
          >
            {groups
              ? groups.map((group) => {
                  const open = !collapsed.has(group.key);
                  return (
                    // biome-ignore lint/a11y/useSemanticElements: groupe d'options d'une listbox, pas un formulaire
                    <div key={group.key} role="group" aria-label={group.label}>
                      <button
                        type="button"
                        aria-expanded={open}
                        title={group.key}
                        onClick={() => toggleGroup(group.key)}
                        className="flex h-7 w-full items-center gap-1.5 rounded-sm px-1.5 text-2xs font-medium text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
                      >
                        <ChevronRightIcon
                          size={12}
                          aria-hidden
                          className={`shrink-0 transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "rotate-90" : ""}`}
                        />
                        <FolderIcon size={12} aria-hidden className="shrink-0" />
                        <span className="truncate">{group.label}</span>
                        <span className="tabular ml-auto">{group.items.length}</span>
                      </button>
                      {open && renderItems(group.items)}
                    </div>
                  );
                })
              : renderItems(items)}
            {items.length === 0 && (
              <p className="p-4 text-center text-sm text-fg-muted">
                {filters.favorites ? t("media.noFavorite") : t("media.noResult")}
              </p>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/** Dates des fichiers (tri « Date »), relues quand la liste des médias change. */
function useFileDates(active: boolean, media: readonly MediaAsset[]): ReadonlyMap<string, number> {
  const [dates, setDates] = useState<ReadonlyMap<string, number>>(new Map());
  const ids = media.map((m) => m.id).join("|");
  // biome-ignore lint/correctness/useExhaustiveDependencies: relu quand la liste des médias change
  useEffect(() => {
    if (!active) return;
    let alive = true;
    void commands
      .getMediaFileDates()
      .then((list) => {
        if (alive) setDates(new Map(list.map((d) => [d.media, d.date_ms])));
      })
      .catch(reportIpcError);
    return () => {
      alive = false;
    };
  }, [active, ids]);
  return dates;
}

function MediaItem({
  asset,
  mode,
  status,
  offline,
  used,
  folder,
  selected,
  scrub,
  openOnDoubleClick,
  selection,
  onSelect,
  onKeyDown,
  dragIds,
}: {
  asset: MediaAsset;
  mode: "list" | "grid";
  status: MediaStatus | undefined;
  offline: boolean;
  /** Posé dans au moins une séquence : un point discret à côté du nom. */
  used: boolean;
  /** Dossier du fichier, seulement si un autre média porte le même nom. */
  folder?: string | undefined;
  selected: boolean;
  /** Aperçu au survol de la vignette (et cible de I, O, F, X). */
  scrub: boolean;
  openOnDoubleClick: boolean;
  /** Ids sélectionnés (menu contextuel sur plusieurs médias). */
  selection: string[];
  /** `open: false` : sélectionner sans ouvrir le moniteur (début d'un glisser). */
  onSelect: (how: "replace" | "toggle" | "range", open?: boolean) => void;
  /** Médias emportés si on glisse celui-ci vers la timeline. */
  dragIds: () => string[];
  onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  const info = asset.info;
  const transcript = useStore(aiStatusesStore)[asset.id];
  const hasAudio = !!info && (info.kind === "audio" || info.audio_streams > 0);
  const Icon = info?.kind === "audio" ? MusicIcon : info?.kind === "image" ? ImageIcon : FilmIcon;
  const name = baseName(asset.path);
  const details = info
    ? info.kind === "audio"
      ? formatTimecode(flicksToSeconds(info.duration), { num: 30, den: 1 })
      : info.kind === "image"
        ? `${info.width}×${info.height}`
        : `${formatTimecode(flicksToSeconds(info.duration), info.fps)} · ${info.width}×${info.height} · ${Math.round((info.fps.num / info.fps.den) * 100) / 100} fps`
    : t("media.analyzing");

  // Glisser vers la timeline (au-delà de 5 px), sinon simple clic.
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    // Maj : plage depuis la dernière sélection ; Cmd ou Ctrl : bascule d'un média.
    const how = e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "replace";
    // Déjà dans une sélection : on attend de savoir si c'est un glisser (toute la sélection
    // part) ou un simple clic (lui seul reste sélectionné).
    const deferSelect = selected && how === "replace";
    // Le moniteur source ne s'ouvre qu'au relâchement sans glisser (pas pendant un dépôt).
    if (!deferSelect) onSelect(how, false);
    if (!info) {
      if (deferSelect) onSelect("replace");
      return;
    }
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    const media = dragIds();
    const move = (ev: globalThis.PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
      dragging = true;
      document.body.style.cursor = "copy";
      mediaDragStore.set({ media, x: ev.clientX, y: ev.clientY, dropped: false });
    };
    const up = (ev: globalThis.PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      document.body.style.cursor = "";
      if (dragging) {
        mediaDragStore.set({ media, x: ev.clientX, y: ev.clientY, dropped: true });
        mediaDragStore.set(null);
      } else if (how === "replace") {
        onSelect("replace");
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const ranges = rangesOf(asset);
  const favorites = ranges.filter((r) => r.kind === "favorite").length;
  const rejected = ranges.filter((r) => r.kind === "rejected").length;
  const marked = ranges.some((r) => r.kind === "marked");
  const badges = (
    <span className="flex flex-wrap items-center gap-1">
      {offline && <Badge tone="danger">{t("media.badges.offline")}</Badge>}
      {favorites > 0 && (
        <Badge title={t("media.badges.favoritesHint", { count: favorites })}>
          <span className="inline-flex items-center gap-0.5">
            <StarIcon size={10} aria-hidden />
            {favorites}
          </span>
        </Badge>
      )}
      {rejected > 0 && (
        <Badge tone="warning" title={t("media.badges.rejectedHint", { count: rejected })}>
          <span className="inline-flex items-center gap-0.5">
            <RejectIcon size={10} aria-hidden />
            {rejected}
          </span>
        </Badge>
      )}
      {marked && <Badge title={t("media.badges.markedHint")}>{t("media.badges.marked")}</Badge>}
      {status?.proxy.state === "running" && (
        <Badge tone="info" title={t("media.badges.proxyHint")}>
          {t("media.badges.proxy")}{" "}
          {status.proxy.progress != null ? `${Math.round(status.proxy.progress * 100)} %` : "…"}
        </Badge>
      )}
      {status?.proxy.state === "pending" && (
        <Badge tone="info">{t("media.badges.proxyPending")}</Badge>
      )}
      {status?.proxy.state === "failed" && (
        <Badge tone="warning" title={status.proxy.message}>
          {t("media.badges.proxyFailed")}
        </Badge>
      )}
      {transcript?.state === "running" || transcript?.state === "pending" ? (
        <TranscribeBadge media={asset.id} />
      ) : transcript?.state === "ready" ? (
        <Badge>{t("media.badges.transcribed")}</Badge>
      ) : null}
      {status?.hdr && <Badge title={t("media.badges.hdrHint")}>HDR</Badge>}
      {status?.variable_frame_rate && <Badge title={t("media.badges.vfrHint")}>VFR</Badge>}
      {status != null && status.rotation_degrees !== 0 && (
        <Badge>{`${status.rotation_degrees}°`}</Badge>
      )}
    </span>
  );

  const targets = selection.includes(asset.id) ? selection : [asset.id];
  const common = {
    id: `media-${asset.id}`,
    role: "option" as const,
    tabIndex: 0,
    "aria-selected": selected,
    title: asset.path,
    "data-flip": asset.id,
    // Tiroir Médias (Scène) : c'est elle qui se soulève quand on la glisse (`DragLift`).
    "data-drawer-tile": true,
    onPointerDown,
    onDoubleClick: () => {
      if (openOnDoubleClick && info) openSource(asset.id, 0);
      else editing.appendMedia(asset.id);
    },
    onKeyDown,
    // Pointable en mode sélection de l'agent (V2).
    ...agentRefAttr({ kind: "media", media: asset.id }),
  };

  const menu = (content: ReactElement) => (
    <ContextMenu trigger={content}>
      <ContextItem onSelect={() => editing.appendMedia(asset.id)}>{t("media.append")}</ContextItem>
      <ContextItem disabled={!info} onSelect={() => openSource(asset.id, 0)}>
        {t("media.openSource")}
      </ContextItem>
      <ContextItem disabled={!info} onSelect={() => toggleRange("favorite", [asset.id])}>
        {t("media.favorite")}
      </ContextItem>
      <ContextItem disabled={!info} onSelect={() => toggleRange("rejected", [asset.id])}>
        {t("media.reject")}
      </ContextItem>
      <ContextItem disabled={!hasAudio} onSelect={() => void transcribe(asset.id)}>
        {t("media.transcribe")}
      </ContextItem>
      <ContextItem onSelect={() => askAgentAbout({ kind: "media", media: asset.id })}>
        {t("agentContext.askAgent")}
      </ContextItem>
      <ContextSeparator />
      <ContextItem onSelect={() => void revealMedia(asset.id)}>
        {t(IS_MAC ? "media.revealMac" : "media.revealOther")}
      </ContextItem>
      {offline && (
        <ContextItem onSelect={() => void relinkMedia(asset.id)}>{t("media.relink")}</ContextItem>
      )}
      <ContextItem danger onSelect={() => removeFromProject(targets)}>
        {t("media.remove", { count: targets.length })}
      </ContextItem>
    </ContextMenu>
  );

  if (mode === "grid") {
    return menu(
      <div
        {...common}
        className={`flex flex-col gap-1 rounded-md p-1 outline-offset-0 ${selected ? "bg-accent-subtle" : "hover:bg-surface-raised"} ${fullyRejected(asset) ? "opacity-50" : ""}`}
      >
        <Poster asset={asset} scrub={scrub} />
        <MediaName name={name} used={used} folder={folder} path={asset.path} />
        {badges}
      </div>,
    );
  }
  return menu(
    <div
      {...common}
      className={`flex items-center gap-2 rounded-sm px-2 py-1.5 outline-offset-0 ${selected ? "bg-accent-subtle" : "hover:bg-surface-raised"} ${fullyRejected(asset) ? "opacity-50" : ""}`}
    >
      {info && info.kind !== "audio" ? (
        <span className="w-12 shrink-0">
          <Poster asset={asset} scrub={scrub} />
        </span>
      ) : (
        <span className="flex h-7 w-12 shrink-0 items-center justify-center rounded-sm bg-bg">
          <Icon size={16} className={selected ? "text-accent" : "text-fg-muted"} aria-hidden />
        </span>
      )}
      <span className="flex min-w-0 flex-1 flex-col">
        <MediaName name={name} used={used} folder={folder} path={asset.path} />
        <span className="tabular truncate text-2xs text-fg-muted">{details}</span>
      </span>
      {badges}
    </div>,
  );
}

/** Nom du média, suivi d'un point discret s'il est déjà posé dans une séquence. */
function MediaName({
  name,
  used,
  folder,
  path,
}: {
  name: string;
  used: boolean;
  /** Dossier du fichier quand un autre média porte le même nom. */
  folder?: string | undefined;
  path: string;
}) {
  const { t } = useTranslation();
  return (
    <span className="flex min-w-0 items-center gap-1.5">
      <span className="truncate text-sm text-fg">{name}</span>
      {folder && (
        <Tooltip label={path}>
          <span className="max-w-24 shrink-0 truncate rounded-sm bg-surface-raised px-1 text-2xs text-fg-muted">
            {folder}
          </span>
        </Tooltip>
      )}
      {used && (
        <Tooltip label={t("media.usedHint")}>
          <span
            role="img"
            aria-label={t("media.usedHint")}
            className="size-1.5 shrink-0 rounded-full bg-fg-muted"
          />
        </Tooltip>
      )}
    </span>
  );
}

/** Nom du dossier qui contient le fichier. */
function parentFolder(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 2] ?? "";
}

/** Texte des transcripts prêts, en minuscules, pour la recherche. */
function useTranscriptTexts(statuses: Record<string, TaskState>): Record<string, string> {
  const [texts, setTexts] = useState<Record<string, string>>({});
  // Transcripts déjà demandés : un transcript refait (prêt, puis en cours, puis prêt) est relu.
  const requested = useRef(new Set<string>());
  const ready = Object.entries(statuses)
    .filter(([, s]) => s.state === "ready")
    .map(([id]) => id)
    .join("|");
  useEffect(() => {
    const ids = ready.split("|").filter(Boolean);
    for (const id of requested.current) if (!ids.includes(id)) requested.current.delete(id);
    for (const id of ids) {
      if (requested.current.has(id)) continue;
      requested.current.add(id);
      void commands
        .getTranscript(id)
        .then((transcript) => {
          if (!transcript) return;
          const text = transcript.segments
            .map((seg) => seg.text)
            .join(" ")
            .toLowerCase();
          setTexts((current) => ({ ...current, [id]: text }));
        })
        .catch((error: unknown) => {
          requested.current.delete(id);
          reportIpcError(error);
        });
    }
  }, [ready]);
  return texts;
}

/**
 * Vignette 16:9 de la vue grille (image à 1 s, ou icône pour un son). `scrub` (Dérush) : au
 * survol, la vignette suit la souris dans le média (24 images par média, mises en cache).
 */
function Poster({ asset, scrub = false }: { asset: MediaAsset; scrub?: boolean }) {
  useStore(assetsVersion);
  const ref = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const info = asset.info;
  const seconds = info ? flicksToSeconds(info.duration) : 0;
  const quantum = Math.max(0.1, seconds / 24);
  const image =
    info && info.kind !== "audio"
      ? info.kind === "video" && hover != null
        ? (thumbnail(asset.id, hover * seconds, quantum) ??
          thumbnail(asset.id, Math.min(1, seconds / 2), 1))
        : thumbnail(asset.id, info.kind === "image" ? 0 : Math.min(1, seconds / 2), 1)
      : null;
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    if (!image) return;
    const scale = Math.min(canvas.width / image.width, canvas.height / image.height);
    const w = image.width * scale;
    const h = image.height * scale;
    ctx.drawImage(image, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
  }, [image]);
  // Vignette retirée (tri, filtre, panneau fermé) : elle ne reste pas la cible de I, O, F, X.
  useEffect(
    () => () => {
      if (hoverStore.get()?.media === asset.id) hoverStore.set(null);
    },
    [asset.id],
  );
  if (info?.kind === "audio") {
    return (
      <div className="flex aspect-video items-center justify-center rounded-sm bg-bg text-fg-muted">
        <MusicIcon size={24} aria-hidden />
      </div>
    );
  }
  // Vignette pas encore prête : squelette (V0, moment n° 4), pas de spinner.
  if (!image) return <div aria-hidden className="skeleton aspect-video w-full rounded-sm" />;
  const onMove = (e: PointerEvent<HTMLCanvasElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const fraction = Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width)));
    setHover(fraction);
    // I, O, F, X visent cette vignette, à la position du pointeur (sans ouvrir le média).
    hoverStore.set({ media: asset.id, seconds: fraction * seconds });
  };
  const onLeave = () => {
    setHover(null);
    if (hoverStore.get()?.media === asset.id) hoverStore.set(null);
  };
  return (
    <canvas
      ref={ref}
      width={192}
      height={108}
      className="aspect-video w-full rounded-sm"
      onPointerMove={scrub && info?.kind === "video" ? onMove : undefined}
      onPointerLeave={scrub ? onLeave : undefined}
    />
  );
}

function useMediaStatuses(): Map<string, MediaStatus> {
  const [statuses, setStatuses] = useState<Map<string, MediaStatus>>(new Map());
  useEffect(() => {
    const apply = (list: MediaStatus[]) => setStatuses(new Map(list.map((s) => [s.media, s])));
    void commands.getMediaStatuses().then(apply).catch(reportIpcError);
    return listenSafe(() => events.mediaStatusChanged.listen((e) => apply(e.payload.statuses)));
  }, []);
  return statuses;
}

/**
 * Médias dont le fichier a disparu (badge « Hors ligne »), revérifié quand la liste change et au
 * retour de focus de la fenêtre (fichier supprimé ou rebranché pendant qu'on était ailleurs).
 */
function useOffline(media: MediaAsset[]): Set<string> {
  const [offline, setOffline] = useState<Set<string>>(new Set());
  const ids = media.map((m) => m.id).join("|");
  const refresh = useCallback(() => {
    void commands
      .getOfflineMedia()
      .then((list) => setOffline(new Set(list)))
      .catch(reportIpcError);
  }, []);
  useEffect(() => {
    if (ids === "") setOffline(new Set());
    else refresh();
  }, [ids, refresh]);
  useEffect(() => {
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [refresh]);
  return offline;
}
