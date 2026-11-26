import * as ContextMenu from "@radix-ui/react-context-menu";
import { useTranslation } from "react-i18next";
import type { Place_Serialize as Place } from "../../bindings";
import {
  addFolderWithDialog,
  browserStore,
  draftAccess,
  moveAccess,
  openAccessInPanel,
  placeName,
  removeAccess,
  renameAccess,
  revealFile,
  revealLabel,
  tagColor,
} from "../../browser/store";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { Badge, IconButton } from "../ui/Button";
import {
  ChevronDownIcon,
  DesktopIcon,
  DownloadIcon,
  DriveIcon,
  FilmIcon,
  FolderAddIcon,
  FolderIcon,
  type Icon,
  MusicIcon,
} from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "../ui/Menu";

const MENU_ITEM =
  "flex h-7 cursor-default select-none items-center gap-2 rounded-md px-2 outline-none data-[disabled]:text-fg-subtle data-[highlighted]:bg-pressed";

const STANDARD_ICONS: Record<string, Icon> = {
  desktop: DesktopIcon,
  downloads: DownloadIcon,
  music: MusicIcon,
  videos: FilmIcon,
};

function placeIcon(place: Place): Icon {
  if (place.kind === "volume") return DriveIcon;
  if (place.standard) return STANDARD_ICONS[place.standard] ?? FolderIcon;
  return FolderIcon;
}

function PlaceGlyph({ place }: { place: Place }) {
  const Glyph = placeIcon(place);
  return (
    <span
      className="flex shrink-0"
      style={place.color ? { color: tagColor(place.color) } : undefined}
    >
      <Glyph size={14} className={place.color ? "" : "text-fg-muted"} aria-hidden />
    </span>
  );
}

function StateBadge({ place }: { place: Place }) {
  const { t } = useTranslation();
  if (place.state === "unplugged") return <Badge>{t("browser.states.unpluggedShort")}</Badge>;
  if (place.state === "missing")
    return <Badge tone="warning">{t("browser.states.missingShort")}</Badge>;
  return null;
}

/** Groupes de la colonne : accès rapides, disques, dossiers standards. */
function groups(places: Place[]): { key: string; labelKey: string; places: Place[] }[] {
  return [
    {
      key: "quick_access",
      labelKey: "browser.groups.quick",
      places: places.filter((p) => p.kind === "quick_access"),
    },
    {
      key: "volume",
      labelKey: "browser.groups.drives",
      places: places.filter((p) => p.kind === "volume"),
    },
    {
      key: "standard",
      labelKey: "browser.groups.folders",
      places: places.filter((p) => p.kind === "standard"),
    },
  ];
}

/** Actions d'un emplacement (menu contextuel de la colonne). */
function PlaceMenuItems({ place, index, count }: { place: Place; index: number; count: number }) {
  const { t } = useTranslation();
  if (place.kind !== "quick_access") {
    return (
      <>
        <ContextMenu.Item className={MENU_ITEM} onSelect={() => draftAccess(place.path)}>
          {t("browser.menu.addAccess")}
        </ContextMenu.Item>
        <ContextMenu.Item className={MENU_ITEM} onSelect={() => void revealFile(place.path)}>
          {revealLabel()}
        </ContextMenu.Item>
      </>
    );
  }
  return (
    <>
      <ContextMenu.Item className={MENU_ITEM} onSelect={() => openAccessInPanel(place.id)}>
        {t("browser.menu.openInPanel")}
      </ContextMenu.Item>
      <ContextMenu.Item className={MENU_ITEM} onSelect={() => renameAccess(place.id)}>
        {t("browser.menu.rename")}
      </ContextMenu.Item>
      <ContextMenu.Item
        className={MENU_ITEM}
        disabled={place.state !== "available"}
        onSelect={() => void revealFile(place.path)}
      >
        {revealLabel()}
      </ContextMenu.Item>
      <ContextMenu.Separator className="-mx-1 my-1 h-px bg-border" />
      <ContextMenu.Item
        className={MENU_ITEM}
        disabled={index === 0}
        onSelect={() => void moveAccess(place.id, index - 1)}
      >
        {t("browser.menu.moveUp")}
      </ContextMenu.Item>
      <ContextMenu.Item
        className={MENU_ITEM}
        disabled={index >= count - 1}
        onSelect={() => void moveAccess(place.id, index + 1)}
      >
        {t("browser.menu.moveDown")}
      </ContextMenu.Item>
      <ContextMenu.Separator className="-mx-1 my-1 h-px bg-border" />
      <ContextMenu.Item className={MENU_ITEM} onSelect={() => void removeAccess(place.id)}>
        {t("browser.menu.remove")}
      </ContextMenu.Item>
    </>
  );
}

/** Colonne des emplacements (panneau Fichiers assez large). */
export function PlacesColumn({
  current,
  onChoose,
  className = "",
}: {
  current: string | null;
  onChoose: (id: string) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  const { places } = useStore(browserStore);
  return (
    <nav
      aria-label={t("browser.places")}
      className={`w-48 shrink-0 flex-col overflow-y-auto border-r border-border py-1.5 ${className}`}
    >
      <div className="flex items-center justify-between pr-1.5 pl-3">
        <span className="text-2xs font-medium text-fg-muted">{t("browser.groups.quick")}</span>
        <IconButton
          icon={FolderAddIcon}
          size="sm"
          label={t("browser.addFolder")}
          actionId="browser.addFolder"
          onClick={() => void addFolderWithDialog()}
        />
      </div>
      {groups(places).map((group) => {
        const quick = group.key === "quick_access";
        if (!quick && group.places.length === 0) return null;
        return (
          <section key={group.key} className="mb-2">
            {!quick && (
              <h3 className="px-3 pt-1.5 pb-1 text-2xs font-medium text-fg-muted">
                {tk(group.labelKey)}
              </h3>
            )}
            {quick && group.places.length === 0 && (
              <p className="px-3 py-1 text-2xs text-fg-subtle">{t("browser.noAccess")}</p>
            )}
            <ul className="flex flex-col gap-px px-1.5">
              {group.places.map((place, index) => {
                const selected = place.id === current;
                return (
                  <li key={place.id}>
                    <ContextMenu.Root>
                      <ContextMenu.Trigger asChild>
                        <button
                          type="button"
                          aria-current={selected ? "true" : undefined}
                          title={place.path}
                          onClick={() => onChoose(place.id)}
                          className={`flex h-7 w-full items-center gap-2 rounded-md px-1.5 text-left text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) ${
                            selected
                              ? "bg-pressed text-fg"
                              : "text-fg-muted hover:bg-hover hover:text-fg"
                          } ${place.state === "available" ? "" : "opacity-60"}`}
                        >
                          <PlaceGlyph place={place} />
                          <span className="min-w-0 flex-1 truncate">{placeName(place)}</span>
                          <StateBadge place={place} />
                        </button>
                      </ContextMenu.Trigger>
                      <ContextMenu.Portal>
                        <ContextMenu.Content className="float-in z-50 min-w-52 rounded-lg bg-overlay/95 p-1 text-sm text-fg shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150">
                          <PlaceMenuItems place={place} index={index} count={group.places.length} />
                        </ContextMenu.Content>
                      </ContextMenu.Portal>
                    </ContextMenu.Root>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </nav>
  );
}

/** Choix de l'emplacement en menu (panneau étroit, comme la bibliothèque). */
export function PlacePicker({
  current,
  onChoose,
  className = "",
}: {
  current: Place | undefined;
  onChoose: (id: string) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  const { places } = useStore(browserStore);
  const accesses = places.filter((p) => p.kind === "quick_access");
  const index = current ? accesses.findIndex((p) => p.id === current.id) : -1;
  return (
    <div
      className={`flex h-9 shrink-0 items-center gap-1 border-b border-border px-1.5 ${className}`}
    >
      <Menu>
        <MenuTrigger asChild>
          <button
            type="button"
            className="flex h-7 min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 text-sm text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover data-[state=open]:bg-pressed"
          >
            {current ? (
              <PlaceGlyph place={current} />
            ) : (
              <FolderIcon size={14} className="text-fg-muted" aria-hidden />
            )}
            <span className="min-w-0 flex-1 truncate text-left font-medium">
              {current ? placeName(current) : t("browser.choosePlace")}
            </span>
            {current && <StateBadge place={current} />}
            <ChevronDownIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
          </button>
        </MenuTrigger>
        <MenuContent className="w-64">
          {groups(places).map((group, i) =>
            group.places.length === 0 ? null : (
              <div key={group.key}>
                {i > 0 && <MenuSeparator />}
                <MenuLabel>{tk(group.labelKey)}</MenuLabel>
                {group.places.map((place) => (
                  <MenuItem
                    key={place.id}
                    checked={place.id === current?.id}
                    onSelect={() => onChoose(place.id)}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      <PlaceGlyph place={place} />
                      <span className="truncate">{placeName(place)}</span>
                      <StateBadge place={place} />
                    </span>
                  </MenuItem>
                ))}
              </div>
            ),
          )}
          <MenuSeparator />
          <MenuItem onSelect={() => void addFolderWithDialog()}>{t("browser.addFolder")}</MenuItem>
          {current?.kind === "quick_access" && (
            <>
              <MenuSeparator />
              <MenuItem onSelect={() => openAccessInPanel(current.id)}>
                {t("browser.menu.openInPanel")}
              </MenuItem>
              <MenuItem onSelect={() => renameAccess(current.id)}>
                {t("browser.menu.rename")}
              </MenuItem>
              <MenuItem
                disabled={index <= 0}
                onSelect={() => void moveAccess(current.id, index - 1)}
              >
                {t("browser.menu.moveUp")}
              </MenuItem>
              <MenuItem onSelect={() => void removeAccess(current.id)}>
                {t("browser.menu.remove")}
              </MenuItem>
            </>
          )}
        </MenuContent>
      </Menu>
      <IconButton
        icon={FolderAddIcon}
        label={t("browser.addFolder")}
        actionId="browser.addFolder"
        onClick={() => void addFolderWithDialog()}
      />
    </div>
  );
}
