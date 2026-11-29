import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Permission } from "../../bindings";
import { monogram } from "../../extensions/marketplace";
import { extensionUrl } from "../../extensions/pluginHost";
import { tk } from "../../i18n";
import {
  CloudIcon,
  DesktopIcon,
  EyeIcon,
  FilmIcon,
  type Icon,
  LinkIcon,
  PenIcon,
} from "../ui/icons";
import "./marketplace.css";

/**
 * Pièces communes des onglets Parcourir et Installées : vignette, pastilles, accès demandés.
 */

const TILE = {
  md: "size-11 rounded-md text-xl",
  lg: "size-20 rounded-xl text-4xl",
} as const;

/**
 * Vignette d'une extension : l'icône de son manifeste quand elle est installée (servie par
 * `bobine-ext`), sinon son initiale. Le catalogue ne donne pas encore d'icône.
 */
export function ExtensionTile({
  id,
  name,
  icon,
  size = "md",
}: {
  id: string;
  name: string;
  icon: string | null;
  size?: keyof typeof TILE;
}) {
  const [broken, setBroken] = useState(false);
  return (
    <span aria-hidden className={`ext-tile ${TILE[size]}`}>
      {icon && !broken ? (
        <img src={extensionUrl(id, icon)} alt="" onError={() => setBroken(true)} />
      ) : (
        monogram(name)
      )}
    </span>
  );
}

export function Badge({
  children,
  tone = "neutral",
}: {
  children: string;
  tone?: "neutral" | "house";
}) {
  return (
    <span
      className={`shrink-0 whitespace-nowrap rounded-sm px-1.5 py-px text-3xs font-medium ${
        tone === "house" ? "bg-accent-subtle text-accent" : "bg-surface-raised text-fg-muted"
      }`}
    >
      {children}
    </span>
  );
}

const PERMISSION_ICONS: Record<Permission["type"], Icon> = {
  project_read: EyeIcon,
  project_write: PenIcon,
  media_frames: FilmIcon,
  network: LinkIcon,
  native_worker: DesktopIcon,
  cloud_render: CloudIcon,
};

/** Une ligne en clair par accès (« Modifie ton projet (annulable) »), avec son icône. */
export function PermissionList({
  permissions,
  compact = false,
}: {
  permissions: Permission[];
  compact?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <ul
      className={
        compact
          ? "flex flex-wrap gap-x-3 gap-y-1 text-2xs text-fg-subtle"
          : "flex flex-col gap-2 text-sm text-fg"
      }
    >
      {permissions.map((p) => {
        const PermissionIcon = PERMISSION_ICONS[p.type];
        return (
          <li
            key={p.type === "network" ? `network:${p.domain}` : p.type}
            className="flex items-center gap-2"
          >
            <PermissionIcon
              size={compact ? 12 : 16}
              aria-hidden
              className={compact ? "shrink-0" : "shrink-0 text-fg-muted"}
            />
            {p.type === "network"
              ? t("extensions.permissions.network", { domain: p.domain })
              : tk(`extensions.permissions.${p.type}`)}
          </li>
        );
      })}
    </ul>
  );
}
