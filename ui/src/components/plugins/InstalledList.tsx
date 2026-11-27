import { useTranslation } from "react-i18next";
import type { ExtensionView, SettingContribution } from "../../bindings";
import {
  extensionsStore,
  fetchFromMarketplace,
  fetchingStore,
  localizedName,
  pluginsTabStore,
  setEnabled,
  uninstall,
  updatesStore,
} from "../../extensions/extensions";
import { isHouse } from "../../extensions/marketplace";
import {
  readSettings,
  settingsVersion,
  settingValue,
  writeSetting,
} from "../../extensions/settings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { NumberField } from "../ui/NumberField";
import { Switch } from "../ui/Toggle";
import { Badge, ExtensionTile, PermissionList } from "./ExtensionParts";

const KINDS = ["plugin", "theme", "skill"] as const;

/**
 * Onglet Installées : une carte par extension, dans le même langage que le catalogue (vignette,
 * nom, auteur), avec l'interrupteur, les réglages du plugin et la mise à jour quand il y en a une.
 */
export function InstalledList() {
  const { t } = useTranslation();
  const list = useStore(extensionsStore);
  if (list.length === 0)
    return (
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <p className="text-sm text-fg-muted">{t("extensions.empty")}</p>
        <Button variant="secondary" onClick={() => pluginsTabStore.set("browse")}>
          {t("extensions.tabs.browse")}
        </Button>
      </div>
    );
  return (
    <div className="flex flex-col gap-6">
      {KINDS.map((kind) => {
        const items = list.filter((e) => e.extension.kind === kind);
        if (items.length === 0) return null;
        return (
          <section key={kind} className="flex flex-col gap-2.5">
            <h3 className="text-2xs font-semibold text-fg-muted">
              {tk(`extensions.kinds.${kind}`)}
            </h3>
            <ul className="flex flex-col gap-3">
              {items.map((item) => (
                <ExtensionCard key={item.extension.id} item={item} />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function ExtensionCard({ item }: { item: ExtensionView }) {
  const { t } = useTranslation();
  const e = item.extension;
  const name = localizedName(e.name);
  const description = localizedName(e.description);
  const update = useStore(updatesStore)[e.id];
  const fetching = useStore(fetchingStore);
  const settings = item.contributes.settings ?? [];
  return (
    <li className="flex flex-col gap-3 rounded-xl bg-field p-3">
      <div className="flex items-center gap-3">
        <ExtensionTile id={e.id} name={name} icon={item.icon ?? null} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <p className="flex items-center gap-1.5">
            <span className="truncate text-sm font-semibold text-fg">{name}</span>
            {isHouse(e.id) && <Badge tone="house">{t("extensions.browse.house")}</Badge>}
            {e.source.type === "dev" && <Badge>{t("extensions.badges.dev")}</Badge>}
            {!item.supported && <Badge>{t("extensions.badges.unsupported")}</Badge>}
          </p>
          <p className="truncate text-2xs text-fg-muted">
            {e.author && `${e.author} · `}
            <span className="tabular">{e.version}</span>
            {update && <span className="tabular text-accent"> → {update}</span>}
          </p>
        </div>
        {/* Interrupteur seul : le nom est écrit à gauche, le libellé sert aux lecteurs d'écran. */}
        <button
          type="button"
          role="switch"
          aria-checked={e.enabled}
          aria-label={t("extensions.enabled", { name })}
          disabled={!item.supported}
          onClick={() => void setEnabled(e.id, !e.enabled)}
          className="no-press flex h-8 shrink-0 items-center self-start disabled:opacity-40"
        >
          <Switch on={e.enabled} />
        </button>
      </div>
      {description && (
        <p className="line-clamp-2 text-2xs leading-normal text-pretty text-fg-muted">
          {description}
        </p>
      )}
      {e.permissions.length > 0 && <PermissionList permissions={e.permissions} compact />}
      {e.enabled && settings.length > 0 && <SettingsFields id={e.id} settings={settings} />}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button variant="ghost" onClick={() => void uninstall(e.id)}>
          {t("extensions.uninstall")}
        </Button>
        {update && (
          <Button
            variant="secondary"
            disabled={fetching !== null}
            onClick={() => void fetchFromMarketplace(e.id, update)}
          >
            {fetching === e.id
              ? t("extensions.browse.fetching")
              : t("extensions.browse.update", { version: update })}
          </Button>
        )}
      </div>
    </li>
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
    <div className="grid grid-cols-[minmax(0,1fr)_10rem] items-center gap-x-4 gap-y-1.5 border-t border-border pt-3 text-sm text-fg-muted">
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
