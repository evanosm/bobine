import * as ContextMenu from "@radix-ui/react-context-menu";
import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import type {
  DirEntry,
  Place_Serialize as Place,
  BrowserView_Serialize as View,
} from "../../bindings";
import { fileAssetsVersion, fileInfo, knownInfos, requestInfo } from "../../browser/fileAssets";
import {
  isPreviewing,
  playPreview,
  previewStore,
  stopPreview,
  togglePreview,
} from "../../browser/preview";
import {
  filterEntries,
  hasFilter,
  needsAllInfo,
  neighbour,
  selectAfterClick,
  sortEntries,
} from "../../browser/sortFilter";
import {
  addFolderWithDialog,
  browserErrorKey,
  browserStore,
  draftAccess,
  placeName,
  removeAccess,
  revealFile,
  revealLabel,
  setFavorite,
  setLabel,
  setView,
  TAG_COLORS,
  tagColor,
  viewFor,
} from "../../browser/store";
import {
  fileDragStore,
  importIntoProject,
  openInSourceMonitor,
  startFileDrag,
} from "../../browser/useFiles";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { AlertIcon, DriveIcon, FolderAddIcon, FolderIcon, LockIcon } from "../ui/icons";
import { Breadcrumb, BrowserToolbar } from "./BrowserToolbar";
import { FileList } from "./FileList";
import { InfoColumn, PreviewBar } from "./PreviewBar";
import { useDirectory } from "./useDirectory";

/** Dossier ouvert dans chaque emplacement (gardé en passant d'un emplacement à l'autre). */
const dirByPlace = createStore<Record<string, string>>({});

function isInside(path: string, root: string): boolean {
  if (path === root) return true;
  const sep = root.includes("\\") ? "\\" : "/";
  return path.startsWith(root.endsWith(sep) ? root : `${root}${sep}`);
}

const MENU_ITEM =
  "flex h-7 cursor-default select-none items-center gap-2 rounded-md px-2 outline-none data-[disabled]:text-fg-subtle data-[highlighted]:bg-pressed";

/**
 * Contenu d'un emplacement (accès rapide, disque, dossier standard) : fil d'Ariane, recherche,
 * filtres, tri, vue liste ou grille, préécoute, colonne d'infos. Partagé par le panneau
 * Fichiers et les panneaux d'accès rapide.
 */
export function BrowserContent({ place, instance }: { place: Place; instance: string }) {
  const { t } = useTranslation();
  const listId = useId();
  const snapshot = useStore(browserStore);
  const assets = useStore(fileAssetsVersion);
  const preview = useStore(previewStore);
  const view = viewFor(place.id);
  const dirKey = `${instance}|${place.id}`;
  const stored = useStore(dirByPlace)[dirKey];
  const dir = stored && isInside(stored, place.path) ? stored : place.path;
  const [query, setQuery] = useState("");
  const directory = useDirectory(
    place.state === "available" ? dir : null,
    view.recursive ? query : "",
  );
  const [selected, setSelected] = useState<string[]>([]);
  const [anchor, setAnchor] = useState<string | null>(null);
  const [focused, setFocused] = useState<string | null>(null);

  const favorites = useMemo(() => new Set(snapshot.config.favorites), [snapshot.config.favorites]);
  const labels = snapshot.config.labels;

  // biome-ignore lint/correctness/useExhaustiveDependencies: `assets` signale l'arrivée de nouvelles durées
  const items = useMemo(() => {
    const ctx = { infos: knownInfos(), favorites, labels, query };
    return sortEntries(filterEntries(directory.entries, view, ctx), view, ctx);
  }, [directory.entries, view, favorites, labels, query, assets]);
  const order = useMemo(() => items.map((e) => e.path), [items]);
  const byPath = useMemo(() => new Map(items.map((e) => [e.path, e])), [items]);

  // Tri ou filtre par durée : il faut la durée de TOUS les fichiers, lue en tâche de fond.
  useEffect(() => {
    if (!needsAllInfo(view)) return;
    requestInfo(
      directory.entries.filter((e) => !e.is_dir && e.kind !== "other").map((e) => e.path),
    );
  }, [directory.entries, view]);

  // Panneau fermé ou emplacement quitté : la préécoute se tait.
  useEffect(
    () => () => {
      if (previewStore.get().path) stopPreview();
    },
    [],
  );

  // Nouveau dossier : sélection et recherche repartent de zéro.
  // biome-ignore lint/correctness/useExhaustiveDependencies: réinitialisé seulement quand le dossier change
  useEffect(() => {
    setSelected([]);
    setAnchor(null);
    setFocused(null);
  }, [directory.dir]);

  const navigate = (path: string) => {
    setQuery("");
    dirByPlace.set((all) => ({ ...all, [dirKey]: path }));
  };
  const up =
    directory.crumbs.length > 1
      ? () => navigate(directory.crumbs[directory.crumbs.length - 2]?.path ?? place.path)
      : null;
  const changeView = (patch: Partial<View>) => setView(place.id, patch);

  const selectedEntries = selected.flatMap((p) => {
    const entry = byPath.get(p);
    return entry ? [entry] : [];
  });
  const files = (list: DirEntry[]) => list.filter((e) => !e.is_dir).map((e) => e.path);
  const focusEntry = focused ? (byPath.get(focused) ?? null) : (selectedEntries[0] ?? null);

  const open = (entry: DirEntry) => {
    if (previewStore.get().path) stopPreview();
    if (entry.is_dir) navigate(entry.path);
    else void openInSourceMonitor(entry.path);
  };

  const isAudio = (entry: DirEntry) =>
    !entry.is_dir && (fileInfo(entry.path)?.kind ?? entry.kind) === "audio";

  const onItemPointerDown = (entry: DirEntry, e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    const mode = e.shiftKey ? "range" : e.metaKey || e.ctrlKey ? "toggle" : "single";
    const alreadyIn = selected.includes(entry.path);
    // Déjà sélectionné, sans modificateur : on attend de savoir si c'est un glisser (toute la
    // sélection part) ou un clic (lui seul reste sélectionné).
    if (!(alreadyIn && mode === "single")) {
      setSelected(selectAfterClick(order, selected, anchor, entry.path, mode));
    }
    if (mode !== "range") setAnchor(entry.path);
    setFocused(entry.path);
    const onWave = e.target instanceof Element && e.target.closest("[data-waveform]");
    // Un dossier se glisse aussi (0.3) : ses médias, sous-dossiers compris, sont importés.
    const paths = (list: DirEntry[]) => list.map((e) => e.path);
    const dragged = alreadyIn && mode === "single" ? paths(selectedEntries) : paths([entry]);
    const click = () => {
      if (alreadyIn && mode === "single") setSelected([entry.path]);
      // Clic sur un son = lecture (la forme d'onde, elle, joue depuis le point cliqué).
      if (mode === "single" && !onWave && isAudio(entry)) togglePreview(entry.path);
    };
    startFileDrag(dragged, { x: e.clientX, y: e.clientY }, click);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>, columns: number) => {
    const mod = e.metaKey || e.ctrlKey;
    const step =
      e.key === "ArrowDown"
        ? columns
        : e.key === "ArrowUp"
          ? -columns
          : columns > 1 && e.key === "ArrowRight"
            ? 1
            : columns > 1 && e.key === "ArrowLeft"
              ? -1
              : 0;
    if (step !== 0 && !(mod && e.key === "ArrowUp")) {
      e.preventDefault();
      const next = neighbour(order, focused ?? selected[selected.length - 1] ?? null, step);
      if (!next) return;
      setFocused(next);
      if (e.shiftKey) setSelected(selectAfterClick(order, selected, anchor ?? next, next, "range"));
      else {
        setSelected([next]);
        setAnchor(next);
        // Passer des bruitages en revue : le suivant se joue tout de suite.
        const entry = byPath.get(next);
        if (entry && isAudio(entry)) playPreview(entry.path);
        else if (previewStore.get().path) stopPreview();
      }
      return;
    }
    if (e.key === "Enter" && focusEntry) {
      e.preventDefault();
      open(focusEntry);
      return;
    }
    if (e.key === "Backspace" || (mod && e.key === "ArrowUp")) {
      e.preventDefault();
      up?.();
      return;
    }
    if (mod && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setSelected(order);
      return;
    }
    if (e.key === "Escape" && (previewStore.get().path || selected.length > 0)) {
      e.preventDefault();
      if (previewStore.get().path) stopPreview();
      else setSelected([]);
    }
  };

  const onSort = (key: View["sort"]) =>
    changeView(
      key === view.sort ? { descending: !view.descending } : { sort: key, descending: false },
    );

  const menu = (entry: DirEntry) => {
    const targets = selected.includes(entry.path) ? selectedEntries : [entry];
    const paths = targets.map((e) => e.path);
    const filePaths = files(targets);
    const allFavorite = paths.every((p) => favorites.has(p));
    const playing = isPreviewing(preview, entry.path);
    return (
      <>
        {entry.is_dir ? (
          <>
            <ContextMenu.Item className={MENU_ITEM} onSelect={() => navigate(entry.path)}>
              {t("browser.menu.open")}
            </ContextMenu.Item>
            <ContextMenu.Item className={MENU_ITEM} onSelect={() => draftAccess(entry.path)}>
              {t("browser.menu.addAccess")}
            </ContextMenu.Item>
          </>
        ) : (
          <>
            {isAudio(entry) && (
              <ContextMenu.Item className={MENU_ITEM} onSelect={() => togglePreview(entry.path)}>
                {playing ? t("browser.stop") : t("browser.play")}
              </ContextMenu.Item>
            )}
            <ContextMenu.Item
              className={MENU_ITEM}
              onSelect={() => void importIntoProject(filePaths)}
            >
              {t("browser.menu.import", { count: filePaths.length })}
            </ContextMenu.Item>
            <ContextMenu.Item
              className={MENU_ITEM}
              onSelect={() => void openInSourceMonitor(entry.path)}
            >
              {t("browser.menu.openSource")}
            </ContextMenu.Item>
          </>
        )}
        <ContextMenu.Separator className="-mx-1 my-1 h-px bg-border" />
        <ContextMenu.Item
          className={MENU_ITEM}
          onSelect={() => void setFavorite(paths, !allFavorite)}
        >
          {allFavorite ? t("browser.menu.unfavorite") : t("browser.menu.favorite")}
        </ContextMenu.Item>
        <ContextMenu.Sub>
          <ContextMenu.SubTrigger className={MENU_ITEM}>
            <span className="flex-1">{t("browser.menu.label")}</span>
          </ContextMenu.SubTrigger>
          <ContextMenu.Portal>
            <ContextMenu.SubContent className="float-in z-50 min-w-40 rounded-lg bg-overlay/95 p-1 text-sm text-fg shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150">
              {TAG_COLORS.map((color) => (
                <ContextMenu.Item
                  key={color}
                  className={MENU_ITEM}
                  onSelect={() => void setLabel(paths, color)}
                >
                  <span
                    aria-hidden
                    className="size-2.5 rounded-full"
                    style={{ backgroundColor: tagColor(color) }}
                  />
                  {tk(`browser.colors.${color}`)}
                </ContextMenu.Item>
              ))}
              <ContextMenu.Separator className="-mx-1 my-1 h-px bg-border" />
              <ContextMenu.Item className={MENU_ITEM} onSelect={() => void setLabel(paths, null)}>
                {t("browser.menu.noLabel")}
              </ContextMenu.Item>
            </ContextMenu.SubContent>
          </ContextMenu.Portal>
        </ContextMenu.Sub>
        <ContextMenu.Separator className="-mx-1 my-1 h-px bg-border" />
        <ContextMenu.Item className={MENU_ITEM} onSelect={() => void revealFile(entry.path)}>
          {revealLabel()}
        </ContextMenu.Item>
      </>
    );
  };

  const rootName = placeName(place);
  const status = directory.status;
  let body: ReactNode;
  if (place.state === "unplugged") {
    body = (
      <EmptyState
        icon={DriveIcon}
        title={t("browser.states.unplugged")}
        text={t("browser.states.unpluggedHint", { name: rootName })}
      />
    );
  } else if (place.state === "missing") {
    body = (
      <EmptyState
        icon={AlertIcon}
        title={t("browser.states.missing")}
        text={t("browser.states.missingHint")}
        action={
          place.kind === "quick_access" ? (
            <div className="flex gap-2">
              <Button onClick={() => void removeAccess(place.id)}>
                {t("browser.states.remove")}
              </Button>
              <Button
                variant="primary"
                icon={FolderAddIcon}
                onClick={() => void addFolderWithDialog()}
              >
                {t("browser.states.pickAgain")}
              </Button>
            </div>
          ) : undefined
        }
      />
    );
  } else if (status === "error" && directory.error) {
    const code = directory.error.code;
    body = (
      <EmptyState
        icon={code === "permission_denied" ? LockIcon : AlertIcon}
        title={tk(browserErrorKey(directory.error))}
        text={code === "permission_denied" ? t("browser.states.permissionHint") : undefined}
        action={<Button onClick={directory.reload}>{t("browser.states.retry")}</Button>}
      />
    );
  } else if (status === "loading" || status === "idle") {
    body = <LoadingRows />;
  } else if (items.length === 0) {
    const filtered = hasFilter(view) || query.trim() !== "";
    body = (
      <EmptyState
        icon={FolderIcon}
        title={filtered ? t("browser.states.noResult") : t("browser.states.emptyFolder")}
        action={
          filtered ? (
            <Button
              onClick={() => {
                setQuery("");
                changeView({
                  kinds: [],
                  max_duration_ms: null,
                  favorites_only: false,
                  label: null,
                });
              }}
            >
              {t("browser.clearFilters")}
            </Button>
          ) : undefined
        }
      />
    );
  } else {
    body = (
      <FileList
        id={listId}
        label={rootName}
        items={items}
        view={view}
        selected={new Set(selected)}
        focused={focused}
        favorites={favorites}
        labels={labels}
        onSort={onSort}
        onItemPointerDown={onItemPointerDown}
        onItemOpen={open}
        onKeyDown={onKeyDown}
        menu={menu}
        onMenuOpen={(entry) => {
          if (!selected.includes(entry.path)) setSelected([entry.path]);
          setFocused(entry.path);
        }}
      />
    );
  }

  const ready = place.state === "available";
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {ready && (
        <>
          <Breadcrumb
            crumbs={
              directory.crumbs.length > 0 ? directory.crumbs : [{ name: "", path: place.path }]
            }
            rootName={rootName}
            onNavigate={navigate}
            onUp={up}
            onReload={directory.reload}
          />
          <BrowserToolbar view={view} query={query} onQuery={setQuery} onView={changeView} />
        </>
      )}
      <div className="flex min-h-0 flex-1">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {body}
          {directory.searching && directory.truncated && (
            <p className="shrink-0 px-3 py-1 text-2xs text-fg-muted">{t("browser.truncated")}</p>
          )}
        </div>
        {ready && <InfoColumn entry={focusEntry} />}
      </div>
      {ready && (
        <PreviewBar
          entry={focusEntry}
          count={items.length}
          selectedCount={selected.length}
          grid={view.layout === "grid"}
          thumbSize={view.thumb_size}
          onThumbSize={(size) => changeView({ thumb_size: size })}
          details
        />
      )}
    </div>
  );
}

function EmptyState({
  icon: Icon,
  title,
  text,
  action,
}: {
  icon: typeof FolderIcon;
  title: string;
  text?: string | undefined;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
      <Icon size={24} className="text-fg-subtle" aria-hidden />
      <p className="text-md text-fg">{title}</p>
      {text && <p className="max-w-64 text-sm text-fg-muted">{text}</p>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

/** Squelette de chargement (V0 : pas de spinner). */
function LoadingRows() {
  const { t } = useTranslation();
  return (
    <div role="status" aria-label={t("browser.states.loading")} className="flex flex-col gap-1 p-2">
      {[72, 54, 64, 40, 58, 46].map((width) => (
        <span key={width} aria-hidden className="flex h-6 items-center gap-2">
          <span className="skeleton size-4 rounded-sm" />
          <span className="skeleton h-3 rounded-sm" style={{ width: `${width}%` }} />
        </span>
      ))}
    </div>
  );
}

/** Fichiers glissés : leur nom (ou leur nombre) suit le pointeur. */
export function DragGhost() {
  const { t } = useTranslation();
  const drag = useStore(fileDragStore);
  if (!drag) return null;
  const first = drag.paths[0]?.split(/[\\/]/).pop() ?? "";
  return createPortal(
    <div
      className="pointer-events-none fixed top-0 left-0 z-50 rounded-md bg-overlay px-2 py-1 text-sm text-fg shadow-[var(--shadow-float)]"
      style={{ transform: `translate(${drag.x + 12}px, ${drag.y + 12}px)` }}
    >
      {drag.paths.length > 1 ? t("browser.dragCount", { count: drag.paths.length }) : first}
    </div>,
    document.body,
  );
}
