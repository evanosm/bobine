import { useState } from "react";
import { extensionUrl } from "../../extensions/pluginHost";
import { PluginIcon } from "../ui/icons";

/**
 * Icône du manifeste d'un plugin (servie par `bobine-ext`), sinon la pièce de puzzle générique
 * (pas d'icône, fichier absent ou illisible). Même taille que les icônes de l'app à côté.
 */
export function PluginGlyph({
  extension,
  icon,
  size,
}: {
  extension: string;
  icon: string | null;
  size: number;
}) {
  const [broken, setBroken] = useState(false);
  if (!icon || broken) {
    return <PluginIcon size={size} aria-hidden className="shrink-0 text-fg-muted" />;
  }
  return (
    <img
      src={extensionUrl(extension, icon)}
      alt=""
      width={size}
      height={size}
      className="shrink-0 rounded-sm object-contain"
      onError={() => setBroken(true)}
    />
  );
}
