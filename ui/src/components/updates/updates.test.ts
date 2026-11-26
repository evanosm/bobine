import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateState } from "../../bindings";

type StatusEvent = { payload: { state: UpdateState; manual: boolean } };
let emit: (event: StatusEvent) => void = () => {};

const saveUpdateSettings = vi.fn(async (_settings: unknown) => {});
const checkForUpdates = vi.fn(async () => {});

vi.mock("../../bindings", () => ({
  commands: {
    getUpdateStatus: vi.fn(async () => ({ state: "idle" })),
    getUpdateSettings: vi.fn(async () => ({
      auto_check: true,
      channel: "stable",
      ignored_version: null,
    })),
    saveUpdateSettings: (s: unknown) => saveUpdateSettings(s),
    checkForUpdates: () => checkForUpdates(),
    ignoreUpdate: vi.fn(async () => {}),
    installUpdate: vi.fn(async () => {}),
  },
  events: {
    updateStatus: {
      listen: async (cb: (event: StatusEvent) => void) => {
        emit = cb;
        return () => {};
      },
    },
  },
}));

const downloading: UpdateState = { state: "downloading", version: "1.2.0", percent: 10 } as never;
const ready: UpdateState = { state: "ready", version: "1.2.0", notes: null } as never;

async function load() {
  vi.resetModules();
  const mod = await import("./updates");
  const { noticeLogStore } = await import("../../lib/notifications");
  noticeLogStore.set([]);
  mod.startUpdateSync();
  await Promise.resolve();
  return { ...mod, noticeLogStore };
}

beforeEach(() => {
  saveUpdateSettings.mockClear();
  checkForUpdates.mockClear();
});

describe("machine d'états des mises à jour", () => {
  it("n'affiche la notification que pendant un téléchargement ou quand la mise à jour est prête", () => {
    const idle: UpdateState = { state: "idle" };
    return load().then(({ updateNoticeShown }) => {
      expect(updateNoticeShown({ state: idle, hidden: false })).toBe(false);
      expect(updateNoticeShown({ state: downloading, hidden: false })).toBe(true);
      expect(updateNoticeShown({ state: ready, hidden: false })).toBe(true);
      expect(updateNoticeShown({ state: ready, hidden: true })).toBe(false);
    });
  });

  it("« Plus tard » masque l'étape en cours, mais l'étape suivante réapparaît", async () => {
    const { updateStore, later } = await load();
    emit({ payload: { state: downloading, manual: false } });
    later();
    expect(updateStore.get().hidden).toBe(true);
    // Même étape (progression) : reste masquée.
    emit({
      payload: {
        state: { state: "downloading", version: "1.2.0", percent: 50 } as never,
        manual: false,
      },
    });
    expect(updateStore.get().hidden).toBe(true);
    // Étape suivante (prête à installer) : revient.
    emit({ payload: { state: ready, manual: false } });
    expect(updateStore.get().hidden).toBe(false);
  });

  it("une vérification demandée à la main fait réapparaître la notification masquée", async () => {
    const { updateStore, later } = await load();
    emit({ payload: { state: ready, manual: false } });
    later();
    emit({ payload: { state: ready, manual: true } });
    expect(updateStore.get().hidden).toBe(false);
  });

  it("annonce « à jour » seulement quand l'utilisateur a demandé la vérification", async () => {
    const { noticeLogStore } = await load();
    emit({ payload: { state: { state: "up_to_date" }, manual: false } });
    expect(noticeLogStore.get()).toHaveLength(0);
    emit({ payload: { state: { state: "up_to_date" }, manual: true } });
    expect(noticeLogStore.get()).toHaveLength(1);
    expect(noticeLogStore.get()[0]?.kind).toBe("ok");
  });

  it("signale un échec de vérification manuelle comme une erreur", async () => {
    const { noticeLogStore } = await load();
    emit({ payload: { state: { state: "failed", message: "hors ligne" } as never, manual: true } });
    expect(noticeLogStore.get()[0]?.kind).toBe("error");
  });

  it("« Ignorer cette version » est retenu tout de suite dans les réglages", async () => {
    const { updateSettingsStore, ignoreVersion } = await load();
    await ignoreVersion("1.2.0");
    expect(updateSettingsStore.get().ignored_version).toBe("1.2.0");
  });

  it("passer au canal bêta enregistre le réglage puis vérifie aussitôt", async () => {
    const { updateSettingsStore, toggleBetaChannel } = await load();
    await toggleBetaChannel();
    expect(updateSettingsStore.get().channel).toBe("beta");
    expect(saveUpdateSettings).toHaveBeenCalledTimes(1);
    expect(checkForUpdates).toHaveBeenCalledTimes(1);
  });

  it("revenir au canal stable ne lance pas de vérification", async () => {
    const { updateSettingsStore, toggleBetaChannel } = await load();
    updateSettingsStore.set((s) => ({ ...s, channel: "beta" }));
    await toggleBetaChannel();
    expect(updateSettingsStore.get().channel).toBe("stable");
    expect(checkForUpdates).not.toHaveBeenCalled();
  });

  it("la vérification automatique s'inverse et s'enregistre", async () => {
    const { updateSettingsStore, toggleAutoCheck } = await load();
    await toggleAutoCheck();
    expect(updateSettingsStore.get().auto_check).toBe(false);
    expect(saveUpdateSettings).toHaveBeenCalledWith(expect.objectContaining({ auto_check: false }));
  });
});
