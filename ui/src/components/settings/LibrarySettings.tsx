import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type LibraryEntry_Serialize as LibraryEntry } from "../../bindings";
import { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { aiSettingsStore } from "../ai/agent";
import { Button, IconButton } from "../ui/Button";
import { CloseIcon, FolderAddIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";

const KINDS = ["video", "audio", "image"] as const;

/** Nombre de fichiers trouvés par type (ce que reçoit l'habillage de la sélection). */
export function countByKind(
  entries: readonly LibraryEntry[],
): Record<(typeof KINDS)[number], number> {
  const counts = { video: 0, audio: 0, image: 0 };
  for (const e of entries)
    if (e.kind === "video" || e.kind === "audio" || e.kind === "image") counts[e.kind] += 1;
  return counts;
}

/**
 * « Mes effets et sons » (lot E4) : dossiers où l'habillage de la sélection peut puiser. Rust
 * garde les dossiers locaux existants (canonisés, 20 au plus) et indexe leurs fichiers ; ici, la
 * liste des dossiers et ce qui y est trouvé.
 */
export function LibrarySettings() {
  const { t } = useTranslation();
  const [folders, setFolders] = useState<string[] | null>(null);
  const [entries, setEntries] = useState<LibraryEntry[] | null>(null);

  const refresh = () => {
    setEntries(null);
    void commands
      .listLibrary()
      .then(setEntries)
      .catch((error: unknown) => {
        setEntries([]);
        reportIpcError(error);
      });
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: lecture unique à l'ouverture
  useEffect(() => {
    void commands.getLibraryFolders().then(setFolders).catch(reportIpcError);
    refresh();
  }, []);

  const save = async (next: string[]) => {
    try {
      const kept = await commands.setLibraryFolders(next);
      setFolders(kept);
      // Les autres réglages de Bob s'enregistrent en entier : ils gardent la liste à jour.
      aiSettingsStore.set((s) => (s ? { ...s, library_folders: kept } : s));
      refresh();
    } catch (error) {
      reportIpcError(error);
    }
  };

  const add = async () => {
    const picked = await open({ directory: true, multiple: true });
    if (!picked || !folders) return;
    const list = Array.isArray(picked) ? picked : [picked];
    await save([...folders, ...list.filter((p) => !folders.includes(p))]);
  };

  if (!folders) return null;
  const counts = entries ? countByKind(entries) : null;

  return (
    <section className="flex flex-col gap-2 border-t border-border pt-3">
      <Tooltip label={t("aiSettings.libraryHint")} side="top">
        <h3 className="self-start text-2xs font-semibold text-fg-muted">
          {t("aiSettings.library")}
        </h3>
      </Tooltip>
      {folders.length === 0 ? (
        <p className="text-xs text-fg-muted">{t("aiSettings.libraryEmpty")}</p>
      ) : (
        <ul className="flex flex-col">
          {folders.map((folder) => (
            <li key={folder} className="flex h-row items-center gap-2">
              <span className="min-w-0 flex-1 truncate text-xs text-fg" title={folder}>
                {folder}
              </span>
              <IconButton
                icon={CloseIcon}
                size="sm"
                label={t("aiSettings.libraryRemove")}
                onClick={() => void save(folders.filter((f) => f !== folder))}
              />
            </li>
          ))}
        </ul>
      )}
      {folders.length > 0 && (
        <p className="tabular text-2xs text-fg-muted" aria-live="polite">
          {counts
            ? KINDS.map((k) => tk(`aiSettings.libraryCount.${k}`, { count: counts[k] })).join(", ")
            : t("aiSettings.libraryReading")}
        </p>
      )}
      <Button
        variant="ghost"
        icon={FolderAddIcon}
        className="self-start"
        onClick={() => void add()}
      >
        {t("aiSettings.libraryAdd")}
      </Button>
    </section>
  );
}
