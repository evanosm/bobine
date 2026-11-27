import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Listing } from "../../bindings";
import {
  browseKindStore,
  extensionError,
  extensionErrorCode,
  extensionsStore,
  fetchFromMarketplace,
  fetchingStore,
  localizedName,
} from "../../extensions/extensions";
import {
  catalogQuery,
  isFiltered,
  isHouse,
  type KindFilter,
  listingAction,
  minimumVersion,
} from "../../extensions/marketplace";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { CheckIcon, ChevronLeftIcon, RefreshIcon } from "../ui/icons";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import { Badge, ExtensionTile, PermissionList } from "./ExtensionParts";

/** Grille du catalogue : une colonne dans la bibliothèque, deux dans le dialogue. */
const GRID = "grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-3";
const SKELETONS = [0, 1, 2, 3];

type Catalog =
  | { status: "loading" }
  | { status: "ready"; items: Listing[]; stale: boolean; fresh: boolean }
  | { status: "error"; offline: boolean; message: string };

/**
 * Onglet Parcourir : catalogue de la marketplace en cartes (recherche, sorte), et la fiche d'une
 * extension au clic. Lisible et installable sans compte ; aucune extension n'est installée d'office.
 */
export function BrowseList() {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const kind = useStore(browseKindStore);
  const [catalog, setCatalog] = useState<Catalog>({ status: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [openId, setOpenId] = useState<string | null>(null);
  // Installer ou mettre à jour change ce que les cartes disent (« Installé »).
  const installed = useStore(extensionsStore);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `installed` et `attempt` relancent la recherche
  useEffect(() => {
    let current = true;
    // Les cartes déjà là restent (atténuées) pendant la recherche : pas de squelette à chaque frappe.
    setCatalog((prev) =>
      prev.status === "ready"
        ? { ...prev, stale: true, fresh: false }
        : prev.status === "error"
          ? { status: "loading" }
          : prev,
    );
    const [text, sort] = catalogQuery(query, kind);
    // On attend la fin de la frappe ; une liste ouverte sans texte part tout de suite.
    const timer = setTimeout(
      () => {
        commands
          .marketplaceSearch(text, sort)
          .then(
            (items) =>
              current &&
              setCatalog((prev) => ({
                status: "ready",
                items,
                stale: false,
                fresh: prev.status === "loading",
              })),
          )
          .catch(
            (error: unknown) =>
              current &&
              setCatalog({
                status: "error",
                offline: extensionErrorCode(error) === "network",
                message: extensionError(error),
              }),
          );
      },
      text ? 250 : 0,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [query, kind, installed, attempt]);

  // Une autre sorte demandée d'ailleurs (« Trouver des thèmes… ») ramène à la liste.
  // biome-ignore lint/correctness/useExhaustiveDependencies: seul le changement de sorte compte
  useEffect(() => setOpenId(null), [kind]);

  const opened =
    catalog.status === "ready" ? catalog.items.find((item) => item.id === openId) : undefined;
  if (opened) return <ListingDetail item={opened} onBack={() => setOpenId(null)} />;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          label={t("extensions.browse.search")}
          value={query}
          onChange={setQuery}
          className="min-w-48 flex-1"
        />
        <Segmented
          size="sm"
          label={t("extensions.browse.kind")}
          value={kind}
          onChange={(next: KindFilter) => browseKindStore.set(next)}
          options={[
            { value: "all", label: t("extensions.browse.all") },
            { value: "plugin", label: t("extensions.kinds.plugin") },
            { value: "theme", label: t("extensions.kinds.theme") },
            { value: "skill", label: t("extensions.kinds.skill") },
          ]}
        />
      </div>
      {catalog.status === "loading" && (
        <ul aria-busy className={GRID}>
          {SKELETONS.map((n) => (
            <SkeletonCard key={n} />
          ))}
        </ul>
      )}
      {catalog.status === "error" && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <p className="text-sm text-fg-muted">
            {catalog.offline ? t("extensions.browse.offline") : catalog.message}
          </p>
          <Button variant="secondary" icon={RefreshIcon} onClick={() => setAttempt((n) => n + 1)}>
            {t("extensions.browse.retry")}
          </Button>
        </div>
      )}
      {catalog.status === "ready" &&
        (catalog.items.length === 0 ? (
          isFiltered(query, kind) ? (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <p className="text-sm text-fg-muted">{t("extensions.browse.none")}</p>
              <Button
                variant="ghost"
                onClick={() => {
                  setQuery("");
                  browseKindStore.set("all");
                }}
              >
                {t("extensions.browse.showAll")}
              </Button>
            </div>
          ) : (
            <p className="text-sm text-fg-muted">{t("extensions.browse.empty")}</p>
          )
        ) : (
          <ul
            className={`${GRID} transition-opacity duration-(--dur-fast) ease-(--ease-out) ${
              catalog.stale ? "opacity-60" : ""
            }`}
          >
            {catalog.items.map((item, index) => (
              <ListingCard
                key={item.id}
                item={item}
                // Cascade courte au premier affichage seulement (jamais pendant une recherche).
                enterDelay={catalog.fresh ? Math.min(index, 8) * 35 : null}
                onOpen={() => {
                  // Revenir de la fiche ne rejoue pas la cascade.
                  setCatalog({ ...catalog, fresh: false });
                  setOpenId(item.id);
                }}
              />
            ))}
          </ul>
        ))}
    </div>
  );
}

/** Icône du manifeste quand l'extension est installée (le catalogue n'en donne pas encore). */
function useInstalledIcon(id: string): string | null {
  const list = useStore(extensionsStore);
  return list.find((e) => e.extension.id === id)?.icon ?? null;
}

function ListingCard({
  item,
  enterDelay,
  onOpen,
}: {
  item: Listing;
  enterDelay: number | null;
  onOpen: () => void;
}) {
  const name = localizedName(item.name);
  const description = localizedName(item.description);
  const icon = useInstalledIcon(item.id);
  return (
    <li
      className={`relative flex flex-col gap-3 rounded-xl bg-field p-3 transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-field-hover ${
        enterDelay === null ? "" : "ext-enter"
      }`}
      style={enterDelay === null ? undefined : { animationDelay: `${enterDelay}ms` }}
    >
      {/* Toute la carte ouvre la fiche ; le bouton d'action reste au-dessus. */}
      <button
        type="button"
        aria-label={name}
        onClick={onOpen}
        className="no-press absolute inset-0 rounded-[inherit]"
      />
      <div className="flex items-center gap-3">
        <ExtensionTile id={item.id} name={name} icon={icon} />
        <div className="flex min-w-0 flex-col gap-0.5">
          <p className="flex items-center gap-1.5">
            <span className="truncate text-sm font-semibold text-fg">{name}</span>
            <HouseBadge id={item.id} />
          </p>
          <p className="truncate text-2xs text-fg-muted">{item.author}</p>
        </div>
      </div>
      <p className="line-clamp-2 min-h-[2lh] text-2xs leading-normal text-pretty text-fg-muted">
        {description}
      </p>
      <div className="mt-auto flex items-center justify-between gap-2">
        <span className="text-2xs text-fg-subtle">{tk(`extensions.kind.${item.kind}`)}</span>
        <ListingButton item={item} />
      </div>
    </li>
  );
}

/** Carte de chargement : mêmes dimensions que la vraie, rien ne saute à l'arrivée du catalogue. */
function SkeletonCard() {
  return (
    <li aria-hidden className="flex flex-col gap-3 rounded-xl bg-field p-3">
      <div className="flex items-center gap-3">
        <span className="skeleton size-11 rounded-md" />
        <div className="flex flex-1 flex-col gap-1.5">
          <span className="skeleton h-3.5 w-1/2 rounded-sm" />
          <span className="skeleton h-3 w-1/4 rounded-sm" />
        </div>
      </div>
      <div className="flex min-h-[2lh] flex-col justify-center gap-1.5 text-2xs leading-normal">
        <span className="skeleton h-2.5 w-full rounded-sm" />
        <span className="skeleton h-2.5 w-3/4 rounded-sm" />
      </div>
      <div className="flex items-center justify-between">
        <span className="skeleton h-3 w-12 rounded-sm" />
        <span className="skeleton h-field w-24 rounded-md" />
      </div>
    </li>
  );
}

function HouseBadge({ id }: { id: string }) {
  const { t } = useTranslation();
  if (!isHouse(id)) return null;
  return <Badge tone="house">{t("extensions.browse.house")}</Badge>;
}

/**
 * Action d'une extension du catalogue : Installer, Mettre à jour, Installé, ou Incompatible (grisé,
 * la version de Bobine demandée en infobulle). `prominent` : bouton principal de la fiche.
 */
function ListingButton({ item, prominent = false }: { item: Listing; prominent?: boolean }) {
  const { t } = useTranslation();
  const fetching = useStore(fetchingStore);
  const action = listingAction(item);
  switch (action.type) {
    case "installed":
      return (
        <span className="inline-flex h-field items-center gap-1.5 px-1 text-2xs font-medium text-fg-subtle">
          <CheckIcon size={14} aria-hidden />
          {t("extensions.browse.installed")}
        </span>
      );
    case "incompatible": {
      const minimum = action.requires ? minimumVersion(action.requires) : null;
      const reason = minimum
        ? t("extensions.browse.requiresAtLeast", { version: minimum })
        : action.requires
          ? t("extensions.browse.requires", { range: action.requires })
          : t("extensions.install.unsupported");
      return (
        <Tooltip label={reason}>
          {/* Un bouton grisé ne reçoit pas le survol : l'infobulle passe par son enveloppe. */}
          {/* biome-ignore lint/a11y/noNoninteractiveTabindex: rend la raison lisible au clavier */}
          <span tabIndex={0} className="relative z-10 rounded-md">
            <Button variant="secondary" disabled>
              {t("extensions.browse.incompatible")}
            </Button>
          </span>
        </Tooltip>
      );
    }
    default: {
      const busy = fetching === item.id;
      const label = busy
        ? t("extensions.browse.fetching")
        : action.type === "install"
          ? t("extensions.browse.install")
          : prominent
            ? t("extensions.browse.update", { version: action.version })
            : t("extensions.browse.updateShort");
      return (
        <Button
          variant={prominent ? "primary" : "secondary"}
          disabled={fetching !== null}
          onClick={() => void fetchFromMarketplace(item.id, item.version)}
          // Largeur stable entre « Installer » et « Téléchargement… ».
          className="relative z-10 min-w-36 justify-center"
        >
          {label}
        </Button>
      );
    }
  }
}

/**
 * Fiche d'une extension : grande vignette, description complète, accès demandés en clair,
 * version, taille. Le bandeau du haut est la place des captures quand l'API en donnera.
 */
function ListingDetail({ item, onBack }: { item: Listing; onBack: () => void }) {
  const { t, i18n } = useTranslation();
  const root = useRef<HTMLDivElement>(null);
  const name = localizedName(item.name);
  const description = localizedName(item.description);
  const icon = useInstalledIcon(item.id);

  // La fiche s'ouvre en haut, même si la liste défilait.
  useLayoutEffect(() => root.current?.scrollIntoView({ block: "start" }), []);

  return (
    <div ref={root} className="ext-enter flex flex-col gap-5">
      <Button variant="ghost" icon={ChevronLeftIcon} className="-ml-2 self-start" onClick={onBack}>
        {t("extensions.tabs.browse")}
      </Button>
      <div className="relative grid aspect-[3/1] min-h-28 place-items-center rounded-lg border border-border bg-surface">
        <ExtensionTile id={item.id} name={name} icon={icon} size="lg" />
        <span className="absolute bottom-3 left-4 text-2xs text-fg-subtle">
          {tk(`extensions.kind.${item.kind}`)}
        </span>
        <span className="tabular absolute right-4 bottom-3 text-2xs text-fg-subtle">
          {item.version}
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h3 className="text-xl font-semibold tracking-tight text-balance text-fg">{name}</h3>
          <p className="flex items-center gap-2 text-sm text-fg-muted">
            <span className="truncate">{item.author || t("extensions.install.noAuthor")}</span>
            <HouseBadge id={item.id} />
          </p>
        </div>
        <ListingButton item={item} prominent />
      </div>
      {description && (
        <p className="selectable text-sm leading-relaxed whitespace-pre-line text-pretty text-fg-muted">
          {description}
        </p>
      )}
      <section className="flex flex-col gap-2.5">
        <h4 className="text-2xs font-semibold text-fg-muted">{t("extensions.detail.access")}</h4>
        {item.permissions.length > 0 ? (
          <PermissionList permissions={item.permissions} />
        ) : (
          <p className="text-sm text-fg">{t("extensions.detail.noAccess")}</p>
        )}
      </section>
      <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1.5 text-sm">
        <dt className="text-fg-muted">{t("extensions.detail.kind")}</dt>
        <dd className="text-fg">{tk(`extensions.kind.${item.kind}`)}</dd>
        <dt className="text-fg-muted">{t("extensions.detail.version")}</dt>
        <dd className="tabular text-fg">{item.version}</dd>
        {item.size > 0 && (
          <>
            <dt className="text-fg-muted">{t("extensions.detail.size")}</dt>
            <dd className="tabular text-fg">{formatBytes(item.size, i18n.language)}</dd>
          </>
        )}
        {item.downloads > 0 && (
          <>
            <dt className="text-fg-muted">{t("extensions.detail.downloads")}</dt>
            <dd className="tabular text-fg">
              {new Intl.NumberFormat(i18n.language).format(item.downloads)}
            </dd>
          </>
        )}
      </dl>
    </div>
  );
}
