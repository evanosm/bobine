import { useTranslation } from "react-i18next";
import type { ExtensionPreview } from "../../bindings";
import {
  chooseAndInspect,
  confirmInstall,
  installStore,
  localizedName,
  pluginsDialogStore,
  pluginsTabStore,
} from "../../extensions/extensions";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Segmented } from "../ui/Segmented";
import { BrowseList } from "./BrowseList";
import { ExtensionTile, PermissionList } from "./ExtensionParts";
import { InstalledList } from "./InstalledList";

/**
 * « Mes extensions » (écran d'export, sans bibliothèque) : onglets Parcourir (catalogue de la
 * marketplace) et Installées. Sur l'écran de montage, les mêmes listes vivent dans l'onglet
 * Extensions de la bibliothèque (`ExtensionsPanel`).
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
        <div className="mb-5">
          <Segmented
            label={t("extensions.title")}
            value={tab}
            onChange={(next) => pluginsTabStore.set(next)}
            options={[
              { value: "browse", label: t("extensions.tabs.browse") },
              { value: "installed", label: t("extensions.tabs.installed") },
            ]}
          />
        </div>
        {tab === "installed" ? <InstalledList /> : <BrowseList />}
      </Dialog>
      <InstallDialog />
    </>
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
      <div className="flex flex-col gap-4 text-sm">
        <div className="flex items-center gap-3">
          <ExtensionTile id={p.id} name={name} icon={null} />
          <p className="text-fg-muted">
            {tk(`extensions.kind.${p.kind}`)} · {p.author || t("extensions.install.noAuthor")} ·{" "}
            <span className="tabular">{formatBytes(p.size, i18n.language)}</span>
          </p>
        </div>
        {dev && <p className="text-warning">{t("extensions.install.devNotice")}</p>}
        {p.signed && <p className="text-fg-muted">{t("extensions.install.verified")}</p>}
        {!p.signed && !dev && p.kind !== "plugin" && (
          <p className="text-fg-muted">{t("extensions.install.unverified")}</p>
        )}
        {p.permissions.length > 0 ? (
          <div className="flex flex-col gap-2.5">
            <p className="font-medium text-fg">{t("extensions.install.canDo")}</p>
            <PermissionList permissions={p.permissions} />
            {p.new_permissions.length > 0 && p.installed_version && (
              <p className="text-warning">{t("extensions.install.newPermissions")}</p>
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
