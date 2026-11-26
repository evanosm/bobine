import * as ContextMenu from "@radix-ui/react-context-menu";
import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { BrowserView_Serialize as BrowserView, DirEntry, SortKey } from "../../bindings";
import {
  fileAssetsVersion,
  fileInfo,
  formatDate,
  formatDuration,
  formatSize,
  requestInfo,
} from "../../browser/fileAssets";
import { isPreviewing, previewStore } from "../../browser/preview";
import { tagColor } from "../../browser/store";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { ChevronDownIcon, ChevronUpIcon, StarIcon } from "../ui/icons";
import { FileGlyph, Thumb, Waveform } from "./FileVisuals";

const ROW = 30;
const OVERSCAN = 6;
const GAP = 6;

export type FileListProps = {
  id: string;
  label: string;
  items: DirEntry[];
  view: BrowserView;
  selected: ReadonlySet<string>;
  focused: string | null;
  favorites: ReadonlySet<string>;
  labels: Readonly<Partial<Record<string, string>>>;
  onSort: (key: SortKey) => void;
  onItemPointerDown: (entry: DirEntry, e: PointerEvent<HTMLElement>) => void;
  onItemOpen: (entry: DirEntry) => void;
  onKeyDown: (e: KeyboardEvent<HTMLElement>, columns: number) => void;
  /** Contenu du menu contextuel d'un élément (il est sélectionné à l'ouverture). */
  menu: (entry: DirEntry) => ReactNode;
  onMenuOpen: (entry: DirEntry) => void;
};

/** Taille de la zone de défilement et position, suivies sans relire le DOM à chaque rendu. */
function useViewport() {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0, top: 0 });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () =>
      setBox({ width: el.clientWidth, height: el.clientHeight, top: el.scrollTop });
    read();
    const observer = new ResizeObserver(read);
    observer.observe(el);
    el.addEventListener("scroll", read, { passive: true });
    return () => {
      observer.disconnect();
      el.removeEventListener("scroll", read);
    };
  }, []);
  return { ref, box };
}

/** Garde l'élément focalisé visible (navigation au clavier). */
function useKeepVisible(
  ref: RefObject<HTMLDivElement | null>,
  row: number,
  rowHeight: number,
  offset = 0,
) {
  useEffect(() => {
    const el = ref.current;
    if (!el || row < 0) return;
    const top = offset + row * rowHeight;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + rowHeight > el.scrollTop + el.clientHeight) {
      el.scrollTop = top + rowHeight - el.clientHeight;
    }
  }, [ref, row, rowHeight, offset]);
}

/** Demande les métadonnées des fichiers affichés (durée, format…). */
function useVisibleInfo(items: DirEntry[]) {
  const key = items.map((e) => e.path).join("\n");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la liste visible
  useEffect(() => {
    requestInfo(items.filter((e) => !e.is_dir && e.kind !== "other").map((e) => e.path));
  }, [key]);
}

export function FileList(props: FileListProps) {
  return props.view.layout === "grid" ? <GridBody {...props} /> : <ListBody {...props} />;
}

// --- Liste ---------------------------------------------------------------------------------

type Column = {
  key: SortKey;
  labelKey: string;
  className: string;
  align?: "right";
};

/** Colonnes de la liste ; les moins utiles disparaissent quand le panneau est étroit. */
const COLUMNS: Column[] = [
  { key: "duration", labelKey: "browser.columns.duration", className: "w-14", align: "right" },
  { key: "kind", labelKey: "browser.columns.kind", className: "hidden w-14 @[560px]:block" },
  {
    key: "size",
    labelKey: "browser.columns.size",
    className: "hidden w-16 @[400px]:block",
    align: "right",
  },
  {
    key: "modified",
    labelKey: "browser.columns.modified",
    className: "hidden w-32 @[680px]:block",
  },
  { key: "added", labelKey: "browser.columns.added", className: "hidden w-32 @[820px]:block" },
];

function SortHeader({
  column,
  view,
  onSort,
  label,
}: {
  column: Pick<Column, "key" | "className" | "align">;
  view: BrowserView;
  onSort: (key: SortKey) => void;
  label: string;
}) {
  const active = view.sort === column.key;
  const Arrow = view.descending ? ChevronDownIcon : ChevronUpIcon;
  return (
    <div className={`${column.className} shrink-0`}>
      <button
        type="button"
        aria-pressed={active}
        onClick={() => onSort(column.key)}
        className={`flex h-6 w-full items-center gap-0.5 rounded-sm px-1 text-2xs font-medium transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg ${column.align === "right" ? "justify-end" : ""} ${active ? "text-fg" : "text-fg-muted"}`}
      >
        <span className="truncate">{label}</span>
        {active && <Arrow size={12} aria-hidden className="shrink-0" />}
      </button>
    </div>
  );
}

function ListBody(props: FileListProps) {
  const { t, i18n } = useTranslation();
  useStore(fileAssetsVersion);
  const preview = useStore(previewStore);
  const { ref, box } = useViewport();
  const { items, view } = props;
  const first = Math.max(0, Math.floor(box.top / ROW) - OVERSCAN);
  const last = Math.min(items.length, Math.ceil((box.top + box.height) / ROW) + OVERSCAN);
  const visible = items.slice(first, last);
  useVisibleInfo(visible);
  const focusedIndex = props.focused ? items.findIndex((e) => e.path === props.focused) : -1;
  useKeepVisible(ref, focusedIndex, ROW);
  const sizeUnits = t("browser.sizeUnits").split(",");

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-7 shrink-0 items-center gap-1 border-b border-border pr-3 pl-2">
        <span className="w-7 shrink-0" />
        <SortHeader
          column={{ key: "name", className: "min-w-0 flex-1" }}
          view={view}
          onSort={props.onSort}
          label={t("browser.columns.name")}
        />
        <span aria-hidden className="hidden w-28 shrink-0 @[480px]:block" />
        {COLUMNS.map((column) => (
          <SortHeader
            key={column.key}
            column={column}
            view={view}
            onSort={props.onSort}
            label={tk(column.labelKey)}
          />
        ))}
      </div>
      <div
        ref={ref}
        id={props.id}
        role="listbox"
        aria-label={props.label}
        aria-multiselectable
        tabIndex={0}
        aria-activedescendant={focusedIndex >= 0 ? `${props.id}-${focusedIndex}` : undefined}
        onKeyDown={(e) => props.onKeyDown(e, 1)}
        className="relative min-h-0 flex-1 overflow-y-auto outline-none"
      >
        <div style={{ height: items.length * ROW }} className="relative">
          {visible.map((entry, i) => {
            const index = first + i;
            const info = fileInfo(entry.path);
            return (
              <ItemMenu key={entry.path} entry={entry} props={props}>
                <div
                  id={`${props.id}-${index}`}
                  role="option"
                  tabIndex={-1}
                  aria-selected={props.selected.has(entry.path)}
                  title={entry.name}
                  onPointerDown={(e) => props.onItemPointerDown(entry, e)}
                  onDoubleClick={() => props.onItemOpen(entry)}
                  className={`absolute inset-x-1 flex h-[30px] items-center gap-1 rounded-sm pr-2 pl-1 text-sm ${rowTone(props, entry)}`}
                  style={{ transform: `translateY(${index * ROW}px)` }}
                >
                  <span className="flex w-7 shrink-0 items-center justify-center">
                    {(info?.kind ?? entry.kind) === "video" || entry.kind === "image" ? (
                      <Thumb
                        entry={entry}
                        info={info}
                        height={22}
                        className="h-[22px] w-7"
                        scrub={false}
                      />
                    ) : (
                      <FileGlyph entry={entry} />
                    )}
                  </span>
                  <span className="flex min-w-0 flex-1 items-center gap-1.5">
                    <span
                      className={`truncate ${isPreviewing(preview, entry.path) ? "text-accent" : "text-fg"}`}
                    >
                      {entry.name}
                    </span>
                    <Marks entry={entry} props={props} />
                  </span>
                  <span className="hidden h-5 w-28 shrink-0 @[480px]:block">
                    {!entry.is_dir && (info?.kind ?? entry.kind) === "audio" && info?.readable && (
                      <Waveform
                        path={entry.path}
                        durationMs={info.duration_ms}
                        className="h-5 w-28"
                      />
                    )}
                  </span>
                  <span className="tabular w-14 shrink-0 truncate text-right text-2xs text-fg-muted">
                    {info?.readable && info.duration_ms > 0
                      ? formatDuration(info.duration_ms, i18n.language)
                      : ""}
                  </span>
                  <span className="hidden w-14 shrink-0 truncate px-1 text-2xs text-fg-muted uppercase @[560px]:block">
                    {entry.is_dir ? t("browser.folder") : extensionOf(entry.name)}
                  </span>
                  <span className="tabular hidden w-16 shrink-0 truncate text-right text-2xs text-fg-muted @[400px]:block">
                    {entry.is_dir ? "" : formatSize(entry.size, i18n.language, sizeUnits)}
                  </span>
                  <span className="tabular hidden w-32 shrink-0 truncate px-1 text-2xs text-fg-muted @[680px]:block">
                    {formatDate(entry.modified_ms, i18n.language)}
                  </span>
                  <span className="tabular hidden w-32 shrink-0 truncate px-1 text-2xs text-fg-muted @[820px]:block">
                    {formatDate(entry.added_ms, i18n.language)}
                  </span>
                </div>
              </ItemMenu>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1) : "";
}

function rowTone(props: FileListProps, entry: DirEntry): string {
  const selected = props.selected.has(entry.path);
  const focused = props.focused === entry.path;
  if (selected) {
    return `bg-accent-subtle ${focused ? "ring-1 ring-accent-border ring-inset" : ""}`;
  }
  return `hover:bg-surface-raised ${focused ? "ring-1 ring-border ring-inset" : ""}`;
}

/** Étoile et étiquette d'un fichier. */
function Marks({ entry, props }: { entry: DirEntry; props: FileListProps }) {
  const label = props.labels[entry.path];
  const favorite = props.favorites.has(entry.path);
  if (!label && !favorite) return null;
  return (
    <span className="flex shrink-0 items-center gap-1">
      {favorite && <StarIcon size={12} className="text-marker" aria-hidden />}
      {label && (
        <span
          aria-hidden
          className="size-2 rounded-full"
          style={{ backgroundColor: tagColor(label) }}
        />
      )}
    </span>
  );
}

function ItemMenu({
  entry,
  props,
  children,
}: {
  entry: DirEntry;
  props: FileListProps;
  children: ReactNode;
}) {
  return (
    <ContextMenu.Root onOpenChange={(open) => open && props.onMenuOpen(entry)}>
      <ContextMenu.Trigger asChild>{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content className="float-in z-50 min-w-52 rounded-lg bg-overlay/95 p-1 text-sm text-fg shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150">
          {props.menu(entry)}
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}

// --- Grille --------------------------------------------------------------------------------

function GridBody(props: FileListProps) {
  const { i18n } = useTranslation();
  useStore(fileAssetsVersion);
  const preview = useStore(previewStore);
  const { ref, box } = useViewport();
  const { items, view } = props;
  const thumbHeight = view.thumb_size;
  const cellMin = Math.round(thumbHeight * 1.5);
  const inner = Math.max(0, box.width - 2 * GAP);
  const columns = Math.max(1, Math.floor((inner + GAP) / (cellMin + GAP)));
  const cellWidth = columns > 0 ? (inner - GAP * (columns - 1)) / columns : cellMin;
  const rowHeight = thumbHeight + 40 + GAP;
  const rows = Math.ceil(items.length / columns);
  const firstRow = Math.max(0, Math.floor(box.top / rowHeight) - 2);
  const lastRow = Math.min(rows, Math.ceil((box.top + box.height) / rowHeight) + 2);
  const visible = items.slice(firstRow * columns, lastRow * columns);
  useVisibleInfo(visible);
  const focusedIndex = props.focused ? items.findIndex((e) => e.path === props.focused) : -1;
  useKeepVisible(ref, focusedIndex >= 0 ? Math.floor(focusedIndex / columns) : -1, rowHeight, GAP);

  return (
    <div
      ref={ref}
      id={props.id}
      role="listbox"
      aria-label={props.label}
      aria-multiselectable
      tabIndex={0}
      aria-activedescendant={focusedIndex >= 0 ? `${props.id}-${focusedIndex}` : undefined}
      onKeyDown={(e) => props.onKeyDown(e, columns)}
      className="relative min-h-0 flex-1 overflow-y-auto outline-none"
    >
      <div style={{ height: rows * rowHeight + GAP }} className="relative">
        {visible.map((entry, i) => {
          const index = firstRow * columns + i;
          const row = Math.floor(index / columns);
          const col = index % columns;
          const info = fileInfo(entry.path);
          const kind = info?.kind ?? entry.kind;
          return (
            <ItemMenu key={entry.path} entry={entry} props={props}>
              <div
                id={`${props.id}-${index}`}
                role="option"
                tabIndex={-1}
                aria-selected={props.selected.has(entry.path)}
                title={entry.name}
                onPointerDown={(e) => props.onItemPointerDown(entry, e)}
                onDoubleClick={() => props.onItemOpen(entry)}
                className={`absolute top-0 left-0 flex flex-col gap-1 rounded-md p-1 ${rowTone(props, entry)}`}
                style={{
                  width: cellWidth,
                  height: rowHeight - GAP,
                  transform: `translate(${GAP + col * (cellWidth + GAP)}px, ${GAP + row * rowHeight}px)`,
                }}
              >
                <span className="relative block shrink-0" style={{ height: thumbHeight }}>
                  {entry.is_dir || kind === "other" ? (
                    <span className="flex size-full items-center justify-center rounded-sm bg-bg">
                      <FileGlyph entry={entry} size={Math.min(32, thumbHeight / 2)} />
                    </span>
                  ) : kind === "audio" ? (
                    <span className="flex size-full items-center rounded-sm bg-bg px-1.5">
                      {info?.readable ? (
                        <Waveform
                          path={entry.path}
                          durationMs={info.duration_ms}
                          className="h-3/5 w-full"
                        />
                      ) : (
                        <FileGlyph entry={entry} size={20} />
                      )}
                    </span>
                  ) : (
                    <Thumb entry={entry} info={info} height={thumbHeight} className="size-full" />
                  )}
                  {info?.readable && info.duration_ms > 0 && (
                    <span className="tabular pointer-events-none absolute right-1 bottom-1 rounded-sm bg-clip-label-band px-1 text-2xs text-clip-label">
                      {formatDuration(info.duration_ms, i18n.language)}
                    </span>
                  )}
                </span>
                <span className="flex min-w-0 items-center gap-1 px-0.5">
                  <span
                    className={`truncate text-sm ${isPreviewing(preview, entry.path) ? "text-accent" : "text-fg"}`}
                  >
                    {entry.name}
                  </span>
                  <Marks entry={entry} props={props} />
                </span>
              </div>
            </ItemMenu>
          );
        })}
      </div>
    </div>
  );
}
