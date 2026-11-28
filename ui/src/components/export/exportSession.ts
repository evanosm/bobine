import { commands, type ExportPreview_Serialize } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { createStore } from "../../lib/store";
import { PRESET_KEY, type Preset, readLocal, type Settings, writeLocal } from "./exportShared";

/**
 * Export sur la scène (0.6.1) : « Exporter » ne change plus d'espace de travail, il ouvre la
 * colonne Export à la place de l'Inspector et dessine les cadres des formats sur l'image. La
 * colonne et les cadres partagent ce choix ; rien ici ne touche au projet.
 */
export type ExportSession = {
  open: boolean;
  presets: Preset[];
  /** Préréglage choisi ; `settings` en est une copie que la section Avancé modifie. */
  base: Preset | null;
  settings: Settings | null;
  modified: boolean;
  /** Aperçu de chaque préréglage tel quel (taille estimée, refus comme `orientation_mismatch`). */
  previews: Record<string, ExportPreview_Serialize>;
};

const CLOSED: ExportSession = {
  open: false,
  presets: [],
  base: null,
  settings: null,
  modified: false,
  previews: {},
};

export const exportSessionStore = createStore<ExportSession>(CLOSED);

let loading = false;

/** Ouvre la colonne Export ; la première fois, charge les préréglages sur le dernier choisi. */
export function openExport(): void {
  exportSessionStore.set((s) => ({ ...s, open: true }));
  if (loading || exportSessionStore.get().presets.length > 0) return;
  loading = true;
  void commands
    .listExportPresets()
    .then((list) => {
      const start = list.find((p) => p.id === readLocal(PRESET_KEY, "")) ?? list[0] ?? null;
      exportSessionStore.set((s) => ({
        ...s,
        presets: list,
        base: s.base ?? start,
        settings: s.settings ?? (start ? structuredClone(start.settings) : null),
      }));
    })
    .catch(reportIpcError)
    .finally(() => {
      loading = false;
    });
}

/** Referme la colonne ; le format choisi et les réglages restent pour la prochaine fois. */
export function closeExport(): void {
  exportSessionStore.set((s) => ({ ...s, open: false }));
}

export function toggleExport(): void {
  if (exportSessionStore.get().open) closeExport();
  else openExport();
}

export function chooseExportPreset(preset: Preset): void {
  exportSessionStore.set((s) => ({
    ...s,
    base: preset,
    settings: structuredClone(preset.settings),
    modified: false,
  }));
  writeLocal(PRESET_KEY, preset.id);
}

/** Modifie une copie des réglages : le préréglage devient « Personnalisé ». */
export function updateExportSettings(change: (s: Settings) => Settings): void {
  exportSessionStore.set((s) =>
    s.settings ? { ...s, settings: change(structuredClone(s.settings)), modified: true } : s,
  );
}

/** Nouvelle liste après un enregistrement ou une suppression ; `choose` devient le choix. */
export function setExportPresets(list: Preset[], choose?: string): void {
  exportSessionStore.set((s) => ({ ...s, presets: list }));
  const session = exportSessionStore.get();
  const kept = list.find((p) => p.id === (choose ?? session.base?.id));
  if (choose && kept) {
    exportSessionStore.set((s) => ({ ...s, base: kept, modified: false }));
  } else if (!kept && list[0]) {
    chooseExportPreset(list[0]);
  }
}

export function setPresetPreviews(previews: Record<string, ExportPreview_Serialize>): void {
  exportSessionStore.set((s) => ({ ...s, previews }));
}

/** Préréglages que Rust refuse sur cette séquence (format vertical d'un projet horizontal). */
export function refusedPresets(session: ExportSession): Set<string> {
  return new Set(
    Object.entries(session.previews)
      .filter(([, preview]) => preview.issues.some((i) => i.code === "orientation_mismatch"))
      .map(([id]) => id),
  );
}
