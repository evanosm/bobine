import { open } from "@tauri-apps/plugin-dialog";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Tooltip } from "../ui/Tooltip";

/** Nom du fichier d'un chemin (barres des deux systèmes). */
function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/**
 * Fichier `.cube` d'un effet LUT (FX-3) : le nom du fichier choisi et le bouton qui ouvre le
 * dialogue du système. Seul ce geste pose un chemin (`SetEffectLut`) : Bob et le MCP ne le
 * peuvent pas.
 */
export function LutFileRow({
  label,
  path,
  frozen,
  onPick,
}: {
  label: string;
  path: string;
  frozen: boolean;
  onPick: (path: string) => void;
}) {
  const { t } = useTranslation();
  const choose = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: t("effects.lut.filter"), extensions: ["cube"] }],
    }).catch(() => null);
    if (typeof picked === "string") onPick(picked);
  };
  return (
    <div className="flex min-h-row items-center justify-between gap-2 text-sm text-fg-muted">
      <span className="shrink-0">{label}</span>
      <Tooltip label={path || t("effects.lut.none")}>
        <span className="min-w-0 flex-1 truncate text-right text-fg">
          {path ? fileName(path) : t("effects.lut.none")}
        </span>
      </Tooltip>
      <Button variant="secondary" disabled={frozen} onClick={() => void choose()}>
        {t("effects.lut.choose")}
      </Button>
    </div>
  );
}
