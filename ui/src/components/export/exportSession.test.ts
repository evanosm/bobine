import { beforeEach, describe, expect, it, vi } from "vitest";
import { defaultVideo, type Preset } from "./exportShared";

function preset(id: string): Preset {
  return {
    version: 1,
    id,
    name: id,
    name_key: null,
    builtin: true,
    settings: {
      container: "mp4",
      video: defaultVideo(),
      audio: { codec: "aac", sample_rate: 48000, channels: 2, bitrate_kbps: 192, loudness: null },
      subtitles: "burned",
    },
  };
}

const PRESETS = [preset("youtube"), preset("shorts")];

vi.mock("../../bindings", () => ({
  commands: { listExportPresets: () => Promise.resolve(PRESETS) },
}));

import { layoutStore } from "../../layout/store";
import {
  chooseExportPreset,
  closeExport,
  exportSessionStore,
  openExport,
  refusedPresets,
  toggleExport,
  updateExportSettings,
} from "./exportSession";

beforeEach(() => {
  closeExport();
});

describe("export sur la scène", () => {
  it("ouvrir l'export ne change pas d'espace de travail et charge les formats", async () => {
    const layout = layoutStore.get();
    openExport();
    expect(exportSessionStore.get().open).toBe(true);
    await vi.waitFor(() => expect(exportSessionStore.get().presets).toHaveLength(2));
    expect(exportSessionStore.get().base?.id).toBe("youtube");
    expect(layoutStore.get()).toBe(layout);
  });

  it("le format choisi et ses réglages restent après fermeture (Ctrl/Cmd+M deux fois)", () => {
    toggleExport();
    chooseExportPreset(preset("shorts"));
    updateExportSettings((s) => ({ ...s, container: "mov" }));
    toggleExport();
    expect(exportSessionStore.get().open).toBe(false);
    expect(exportSessionStore.get().base?.id).toBe("shorts");
    expect(exportSessionStore.get().settings?.container).toBe("mov");
    expect(exportSessionStore.get().modified).toBe(true);
  });

  it("choisir un format repart de ses réglages, sans modification", () => {
    updateExportSettings((s) => ({ ...s, container: "mov" }));
    chooseExportPreset(preset("youtube"));
    expect(exportSessionStore.get().settings?.container).toBe("mp4");
    expect(exportSessionStore.get().modified).toBe(false);
  });

  it("un format refusé par Rust (orientation) est connu des cadres et de la liste", () => {
    const ok = { resolved: {} as never, issues: [] };
    const refused = {
      resolved: {} as never,
      issues: [{ field: "video.size", code: "orientation_mismatch" }],
    };
    const session = { ...exportSessionStore.get(), previews: { youtube: ok, shorts: refused } };
    expect([...refusedPresets(session)]).toEqual(["shorts"]);
  });
});
