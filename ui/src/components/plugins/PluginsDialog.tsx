import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type ExtensionKind,
  type ExtensionPreview,
  type ExtensionView,
  type Listing,
  type Permission,
  type SettingContribution,
} from "../../bindings";
import {
  browseKindStore,
  chooseAndInspect,
  confirmInstall,
  extensionError,
  extensionsStore,
  fetchFromMarketplace,
  installStore,
  localizedName,
  pluginsDialogStore,
  pluginsTabStore,
  setEnabled,
  uninstall,
  updatesStore,
} from "../../extensions/extensions";
import {
  readSettings,
  settingsVersion,
  settingValue,
  writeSetting,
} from "../../extensions/settings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { NumberField } from "../ui/NumberField";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";

/**
 * Extensions (lots P1 et P3 des plugins) : l'onglet « Installées » (activer d'un geste, ce que
 * chacune peut faire écrit en clair, mise à jour proposée) et l'onglet « Parcourir » (catalogue de
 * la marketplace, lisible et installable sans compte).
 */
export function PluginsDialog() {
  const { t } = useTranslation();
  const open = useStore(pluginsDialogStore);
  const tab = useStore(pluginsTabStore);
  if (!open) return <InstallDialog />;
  return (
    <>
      <Dialog
        onClose={() => pluginsDialogStore.set(false)}
        title={t("extensions.title")}
        width="lg"
        actions={
          <>
            <Button variant="ghost" onClick={() => void chooseAndInspect(true)}>
              {t("extensions.loadDev")}
            </Button>
            <Button variant="secondary" onClick={() => void chooseAndInspect(false)}>
              {t("extensions.installFile")}
            </Button>
          </>
        }
      >
        <div className="mb-4">
          <Segmented
            label={t("extensions.title")}
            value={tab}
            onChange={(next) => pluginsTabStore.set(next)}
            options={[
              { value: "installed", label: t("extensions.tabs.installed") },
              { value: "browse", label: t("extensions.tabs.browse") },
            ]}
          />
        </div>
        {tab === "installed" ? <InstalledList /> : <BrowseList />}
      </Dialog>
      <InstallDialog />
    </>
  );
}

export function InstalledList() {
  const { t } = useTranslation();
  const list = useStore(extensionsStore);
  const kinds = ["plugin", "theme", "skill"] as const;
  if (list.length === 0)
    return <p className="py-6 text-sm text-fg-muted">{t("extensions.empty")}</p>;
  return (
    <div className="flex flex-col gap-5">
      {kinds.map((kind) => {
        const items = list.filter((e) => e.extension.kind === kind);
        if (items.length === 0) return null;
        return (
          <section key={kind} className="flex flex-col gap-1">
            <h3 className="text-2xs font-semibold text-fg-muted">
              {tk(`extensions.kinds.${kind}`)}
            </h3>
            <ul className="flex flex-col">
              {items.map((item) => (
                <ExtensionRow key={item.extension.id} item={item} />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

type KindFilter = "all" | ExtensionKind;

/** Catalogue de la marketplace : recherche, sorte, et pour chaque extension ce qu'elle demande. */
export function BrowseList() {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const kind = useStore(browseKindStore);
  const [state, setState] = useState<
    | { status: "loading" }
    | { status: "ready"; items: Listing[] }
    | { status: "error"; message: string }
  >({ status: "loading" });
  // Installer ou mettre à jour change ce que la liste affiche (« Installé »).
  const installed = useStore(extensionsStore);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `installed` relance la recherche
  useEffect(() => {
    let current = true;
    // Une frappe sur trois ne part pas : on attend que l'utilisateur ait fini d'écrire.
    const timer = setTimeout(() => {
      commands
        .marketplaceSearch(query, kind === "all" ? null : kind)
        .then((items) => current && setState({ status: "ready", items }))
        .catch(
          (error: unknown) =>
            current && setState({ status: "error", message: extensionError(error) }),
        );
    }, 250);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [query, kind, installed]);

  return (
    <div className="flex flex-col gap-3">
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
      {state.status === "loading" && (
        <p className="py-6 text-sm text-fg-muted">{t("extensions.browse.loading")}</p>
      )}
      {state.status === "error" && <p className="py-6 text-sm text-danger">{state.message}</p>}
      {state.status === "ready" &&
        (state.items.length === 0 ? (
          <p className="py-6 text-sm text-fg-muted">{t("extensions.browse.none")}</p>
        ) : (
          <ul className="flex flex-col">
            {state.items.map((item) => (
              <ListingRow key={item.id} item={item} />
            ))}
          </ul>
        ))}
    </div>
  );
}

function ListingRow({ item }: { item: Listing }) {
  const { t, i18n } = useTranslation();
  const name = localizedName(item.name);
  const upToDate = item.installed === item.version;
  const action = !item.supported
    ? null
    : upToDate
      ? null
      : item.installed
        ? t("extensions.browse.update", { version: item.version })
        : t("extensions.browse.install");
  return (
    <li className="flex items-start gap-3 border-b border-border py-2.5 last:border-b-0">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2 text-sm font-medium text-fg">
          <span className="truncate">{name}</span>
          <span className="tabular shrink-0 text-2xs text-fg-subtle">{item.version}</span>
          <Badge>{tk(`extensions.kind.${item.kind}`)}</Badge>
          {!item.supported && <Badge>{t("extensions.badges.unsupported")}</Badge>}
        </span>
        <span className="text-2xs text-fg-muted">
          {item.author} · {formatBytes(item.size, i18n.language)}
        </span>
        {/* Les accès se lisent à l'installation (dialogue de confirmation), pas dans la liste. */}
        {localizedName(item.description) && (
          <span className="line-clamp-2 text-2xs text-fg-muted">
            {localizedName(item.description)}
          </span>
        )}
      </div>
      {upToDate ? (
        <span className="shrink-0 py-1.5 text-2xs text-fg-subtle">
          {t("extensions.browse.installed")}
        </span>
      ) : (
        action && (
          <Button
            variant="secondary"
            onClick={() => void fetchFromMarketplace(item.id, item.version)}
          >
            {action}
          </Button>
        )
      )}
    </li>
  );
}

function ExtensionRow({ item }: { item: ExtensionView }) {
  const { t } = useTranslation();
  const e = item.extension;
  const name = localizedName(e.name);
  const dev = e.source.type === "dev";
  const update = useStore(updatesStore)[e.id];
  return (
    <li className="flex items-start gap-3 border-b border-border py-2.5 last:border-b-0">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2 text-sm font-medium text-fg">
          <span className="truncate">{name}</span>
          <span className="tabular shrink-0 text-2xs text-fg-subtle">{e.version}</span>
          {dev && <Badge>{t("extensions.badges.dev")}</Badge>}
          {!item.supported && <Badge>{t("extensions.badges.unsupported")}</Badge>}
        </span>
        {e.author && <span className="text-2xs text-fg-muted">{e.author}</span>}
        {localizedName(e.description) && (
          <span className="line-clamp-2 text-2xs text-fg-muted">
            {localizedName(e.description)}
          </span>
        )}
        {e.permissions.length > 0 && <PermissionList permissions={e.permissions} />}
        {e.enabled && (item.contributes.settings?.length ?? 0) > 0 && (
          <SettingsFields id={e.id} settings={item.contributes.settings ?? []} />
        )}
        {update && (
          <div className="mt-1.5">
            <Button variant="secondary" onClick={() => void fetchFromMarketplace(e.id, update)}>
              {t("extensions.browse.update", { version: update })}
            </Button>
          </div>
        )}
      </div>
      {/* Interrupteur seul : le nom est déjà écrit à gauche, le libellé sert aux lecteurs d'écran. */}
      <button
        type="button"
        role="switch"
        aria-checked={e.enabled}
        aria-label={t("extensions.enabled", { name })}
        disabled={!item.supported}
        onClick={() => void setEnabled(e.id, !e.enabled)}
        className="no-press flex h-8 shrink-0 items-center disabled:opacity-40"
      >
        <Switch on={e.enabled} />
      </button>
      <Button variant="ghost" onClick={() => void uninstall(e.id)}>
        {t("extensions.uninstall")}
      </Button>
    </li>
  );
}

function Badge({ children }: { children: string }) {
  return (
    <span className="shrink-0 whitespace-nowrap rounded-sm bg-surface-raised px-1.5 py-px text-3xs font-medium text-fg-muted">
      {children}
    </span>
  );
}

/** Une ligne en clair par permission (« Modifie ton projet, chaque changement s'annule »). */
function PermissionList({ permissions }: { permissions: Permission[] }) {
  const { t } = useTranslation();
  return (
    <ul className="mt-1 flex flex-col gap-0.5 text-2xs text-fg-muted">
      {permissions.map((p) => (
        <li key={p.type === "network" ? `network:${p.domain}` : p.type}>
          {p.type === "network"
            ? t("extensions.permissions.network", { domain: p.domain })
            : tk(`extensions.permissions.${p.type}`)}
        </li>
      ))}
    </ul>
  );
}

/** Confirmation avant installation : ce que c'est, qui l'a fait, ce que ça pourra faire. */
function InstallDialog() {
  const { t, i18n } = useTranslation();
  const pending = useStore(installStore);
  if (!pending) return null;
  const p: ExtensionPreview = pending.preview;
  const dev = pending.source === "file" && pending.dev;
  const name = localizedName(p.name);
  const reason = !p.supported
    ? t("extensions.install.unsupported")
    : !p.installable
      ? t("extensions.install.unsigned")
      : null;
  return (
    <Dialog
      onClose={() => installStore.set(null)}
      title={
        p.installed_version
          ? t("extensions.install.updateTitle", { name, from: p.installed_version, to: p.version })
          : t("extensions.install.title", { name })
      }
      description={localizedName(p.description) || undefined}
      actions={
        <>
          <Button variant="secondary" onClick={() => installStore.set(null)}>
            {t("extensions.install.cancel")}
          </Button>
          <Button
            variant="primary"
            disabled={reason !== null}
            onClick={() => void confirmInstall()}
          >
            {p.installed_version ? t("extensions.install.update") : t("extensions.install.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-fg-muted">
          {tk(`extensions.kind.${p.kind}`)} · {p.author || t("extensions.install.noAuthor")} ·{" "}
          {formatBytes(p.size, i18n.language)}
        </p>
        {dev && <p className="text-warning">{t("extensions.install.devNotice")}</p>}
        {p.signed && <p className="text-fg-muted">{t("extensions.install.verified")}</p>}
        {!p.signed && !dev && p.kind !== "plugin" && (
          <p className="text-fg-muted">{t("extensions.install.unverified")}</p>
        )}
        {p.permissions.length > 0 ? (
          <div>
            <p className="font-medium text-fg">{t("extensions.install.canDo")}</p>
            <PermissionList permissions={p.permissions} />
            {p.new_permissions.length > 0 && p.installed_version && (
              <p className="mt-2 text-warning">{t("extensions.install.newPermissions")}</p>
            )}
          </div>
        ) : (
          <p className="text-fg-muted">{t("extensions.install.noPermission")}</p>
        )}
        {reason && <p className="text-danger">{reason}</p>}
      </div>
    </Dialog>
  );
}

/**
 * Réglages d'un plugin, générés depuis son manifeste : le plugin n'a pas à dessiner ses réglages,
 * et ils ont partout la même allure. Une valeur s'enregistre dès qu'on la change.
 */
function SettingsFields({ id, settings }: { id: string; settings: SettingContribution[] }) {
  useStore(settingsVersion);
  const saved = readSettings(id);
  return (
    // Libellés de manifeste souvent longs : ils passent à la ligne à gauche, le contrôle garde sa largeur à droite.
    <div className="mt-2 grid grid-cols-[minmax(0,1fr)_10rem] items-center gap-x-4 gap-y-1.5 text-sm text-fg-muted">
      {settings.map((s) => {
        const label = localizedName(s.label);
        const value = settingValue(s, saved);
        switch (s.type) {
          case "toggle":
            return (
              <button
                key={s.id}
                type="button"
                role="switch"
                aria-checked={value === true}
                onClick={() => writeSetting(id, s.id, value !== true)}
                className="no-press col-span-2 grid min-h-7 grid-cols-subgrid items-center text-left"
              >
                <span>{label}</span>
                <span className="flex justify-end">
                  <Switch on={value === true} />
                </span>
              </button>
            );
          case "number":
            return (
              <label key={s.id} className="col-span-2 grid min-h-7 grid-cols-subgrid items-center">
                <span>{label}</span>
                <NumberField
                  label=""
                  compact
                  value={typeof value === "number" ? value : (s.default ?? 0)}
                  unit=""
                  defaultValue={s.default ?? 0}
                  min={s.min ?? undefined}
                  max={s.max ?? undefined}
                  precision={2}
                  step={0.1}
                  onCommit={(v) => writeSetting(id, s.id, v)}
                />
              </label>
            );
          case "choice":
            return (
              <label key={s.id} className="col-span-2 grid min-h-7 grid-cols-subgrid items-center">
                <span>{label}</span>
                <select
                  value={String(value)}
                  onChange={(event) => writeSetting(id, s.id, event.target.value)}
                  className="h-7 field px-1.5 text-fg outline-none"
                >
                  {s.choices.map((choice) => (
                    <option key={choice} value={choice}>
                      {choice}
                    </option>
                  ))}
                </select>
              </label>
            );
          case "text":
            return (
              <label key={s.id} className="col-span-2 grid min-h-7 grid-cols-subgrid items-center">
                <span>{label}</span>
                <input
                  defaultValue={String(value)}
                  maxLength={500}
                  onBlur={(event) => writeSetting(id, s.id, event.target.value)}
                  className="h-7 field px-2 text-fg outline-none"
                />
              </label>
            );
          default:
            // Type de réglage d'une version plus récente de l'API : rien à dessiner ici.
            return null;
        }
      })}
    </div>
  );
}
