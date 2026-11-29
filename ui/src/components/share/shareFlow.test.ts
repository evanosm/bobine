import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView_Serialize as AccountView,
  Claims_Serialize as Claims,
  ExportTask,
  ShareUploadEvent,
} from "../../bindings";

/**
 * Parcours du partage contre un faux serveur (§8) : les commandes Tauri sont remplacées par des
 * réponses écrites ici, les événements d'envoi et de la file d'export sont poussés à la main.
 */
const listeners = vi.hoisted(() => ({
  upload: null as ((e: { payload: ShareUploadEvent }) => void) | null,
  queue: null as ((e: { payload: { tasks: ExportTask[] } }) => void) | null,
}));
const ipc = vi.hoisted(() => ({
  shareUpload: vi.fn(),
  shareCreateLink: vi.fn(),
  shareWebState: vi.fn(),
  sharePreflight: vi.fn(),
  shareUploadCancel: vi.fn(async () => null),
  getExportQueue: vi.fn(async () => []),
}));
const notices = vi.hoisted(() => ({ notify: vi.fn((..._args: unknown[]) => "n") }));
vi.mock("../../bindings", () => ({
  commands: ipc,
  events: {
    shareUploadEvent: {
      listen: vi.fn(async (fn: typeof listeners.upload) => {
        listeners.upload = fn;
        return () => undefined;
      }),
    },
    exportQueueChanged: {
      listen: vi.fn(async (fn: typeof listeners.queue) => {
        listeners.queue = fn;
        return () => undefined;
      }),
    },
  },
}));
vi.mock("../../lib/notifications", () => notices);
vi.mock("../../lib/attention", () => ({ tellWhenAway: vi.fn(async () => undefined) }));

import { shareWhenDone, startExportSync } from "../export/exportStore";
import {
  canExportAndShare,
  checkBeforeRender,
  shareDialogStore,
  shareStatus,
  startUpload,
  type UploadState,
  uploadsStore,
  WEB_FOLLOW_FOR_MS,
  webPollDelay,
} from "./share";

const LINK = { id: "l1", slug: "s1", url: "https://genez.app/v/s1" };
const refused = (code: string, more: object = {}) => ({
  code,
  used: null,
  limit: null,
  detail: "",
  ...more,
});

function account(over: Partial<AccountView> = {}): AccountView {
  const claims = { plan: "pro" } as unknown as Claims;
  return {
    configured: true,
    signed_in: true,
    email: "evan@exemple.fr",
    first_name: null,
    access: { status: "active", claims },
    pricing_available: true,
    mcp_allowed: false,
    ...over,
  };
}

function push(update: ShareUploadEvent["update"]): void {
  listeners.upload?.({ payload: { task: "t1", update } });
}

/**
 * Ouvre la fenêtre sur un export, lance le partage, puis le serveur ouvre le fichier (réponses
 * du faux serveur posées avant).
 */
async function openAndStart(): Promise<void> {
  shareDialogStore.set({ path: "/exports/Fin.mp4", task: null, starting: false, error: null });
  await startUpload("/exports/Fin.mp4");
  push({ type: "opened", file_id: "f1", bytes: 2e9 });
  await vi.advanceTimersByTimeAsync(0);
}

beforeEach(() => {
  vi.useFakeTimers();
  uploadsStore.set({});
  shareDialogStore.set(null);
  for (const fn of Object.values(ipc)) fn.mockReset();
  notices.notify.mockClear();
  ipc.shareUpload.mockResolvedValue({ task: "t1", name: "Fin.mp4", bytes: 2e9 });
  ipc.shareCreateLink.mockResolvedValue(LINK);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("lien dès le début de l'envoi", () => {
  it("crée le lien juste après l'ouverture de l'envoi, avant que le fichier soit parti", async () => {
    await openAndStart();
    expect(ipc.shareCreateLink).toHaveBeenCalledWith("f1", expect.any(String));
    const upload = uploadsStore.get().t1;
    expect(upload?.link).toEqual(LINK);
    expect(upload?.state).toBe("uploading");
    // Aucun message : la fenêtre ouverte montre le lien et son bouton de copie.
    expect(notices.notify).not.toHaveBeenCalled();
  });

  it("un lien refusé n'arrête pas l'envoi et se redemande quand le fichier est en ligne", async () => {
    ipc.shareCreateLink.mockRejectedValueOnce(refused("network"));
    await openAndStart();
    expect(uploadsStore.get().t1?.linkError?.code).toBe("network");
    ipc.shareWebState.mockResolvedValue("pending");
    push({ type: "done", file_id: "f1" });
    await vi.waitFor(() => expect(uploadsStore.get().t1?.link).toEqual(LINK));
    expect(uploadsStore.get().t1?.linkError).toBeNull();
  });
});

describe("version web faite sur la machine (§9)", () => {
  it("montre la préparation pour le web avant l'envoi, et le lien attend l'ouverture du fichier", async () => {
    shareDialogStore.set({ path: "/exports/Fin.mov", task: null, starting: false, error: null });
    await startUpload("/exports/Fin.mov");
    const upload = () => uploadsStore.get().t1;
    expect(upload()?.state).toBe("preparing");
    push({ type: "preparing", progress: 0.42 });
    expect(upload() && shareStatus(upload() as UploadState)).toEqual({
      kind: "converting",
      percent: 42,
    });
    expect(ipc.shareCreateLink).not.toHaveBeenCalled();
    push({ type: "opened", file_id: "f9", bytes: 61_200_000 });
    await vi.advanceTimersByTimeAsync(0);
    expect(ipc.shareCreateLink).toHaveBeenCalledWith("f9", expect.any(String));
    expect(upload()).toMatchObject({ state: "uploading", bytes: 61_200_000, fileId: "f9" });
  });

  it("rejoue les nouvelles arrivées avant que la tâche soit connue (export déjà lisible, vite ouvert)", async () => {
    ipc.shareUpload.mockImplementationOnce(async () => {
      push({ type: "opened", file_id: "f2", bytes: 5e8 });
      return { task: "t1", name: "Fin.mp4", bytes: 5e8 };
    });
    shareDialogStore.set({ path: "/exports/Fin.mp4", task: null, starting: false, error: null });
    await startUpload("/exports/Fin.mp4");
    await vi.advanceTimersByTimeAsync(0);
    expect(uploadsStore.get().t1?.fileId).toBe("f2");
    expect(ipc.shareCreateLink).toHaveBeenCalledWith("f2", expect.any(String));
  });

  it("un arrêt pendant la préparation retire le partage et ferme la fenêtre", async () => {
    shareDialogStore.set({ path: "/exports/Fin.mov", task: null, starting: false, error: null });
    await startUpload("/exports/Fin.mov");
    push({ type: "preparing", progress: 0.1 });
    push({ type: "cancelled" });
    expect(uploadsStore.get().t1).toBeUndefined();
    expect(shareDialogStore.get()).toBeNull();
    expect(ipc.shareCreateLink).not.toHaveBeenCalled();
  });
});

describe("version web suivie jusqu'à prête", () => {
  it("demande l'état du fichier après l'envoi, et « Lien prêt » attend la version web", async () => {
    await openAndStart();
    shareDialogStore.set(null); // fenêtre fermée : le message viendra à la fin
    ipc.shareWebState
      .mockResolvedValueOnce("pending")
      .mockResolvedValueOnce("pending")
      .mockResolvedValueOnce("ready");
    push({ type: "done", file_id: "f1" });
    expect(uploadsStore.get().t1?.web).toBe("pending");
    expect(notices.notify).not.toHaveBeenCalled();
    for (let attempt = 0; attempt < 3; attempt++) {
      await vi.advanceTimersByTimeAsync(webPollDelay(attempt));
    }
    expect(ipc.shareWebState).toHaveBeenCalledTimes(3);
    expect(ipc.shareWebState).toHaveBeenCalledWith("f1");
    expect(uploadsStore.get().t1?.web).toBe("ready");
    expect(notices.notify).toHaveBeenCalledTimes(1);
    expect(notices.notify.mock.calls[0]?.[0]).toBe("ok");
    // Prête : plus aucune question au serveur.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ipc.shareWebState).toHaveBeenCalledTimes(3);
  });

  it("fenêtre ouverte : la ligne d'état change, sans message par-dessus", async () => {
    await openAndStart();
    ipc.shareWebState.mockResolvedValue("ready");
    push({ type: "done", file_id: "f1" });
    await vi.advanceTimersByTimeAsync(webPollDelay(0));
    expect(uploadsStore.get().t1?.web).toBe("ready");
    expect(notices.notify).not.toHaveBeenCalled();
  });

  it("insiste après une coupure réseau, s'arrête si le fichier n'existe plus", async () => {
    await openAndStart();
    ipc.shareWebState
      .mockRejectedValueOnce(refused("network"))
      .mockRejectedValueOnce(refused("not_found"));
    push({ type: "done", file_id: "f1" });
    await vi.advanceTimersByTimeAsync(webPollDelay(0) + webPollDelay(1));
    expect(ipc.shareWebState).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(WEB_FOLLOW_FOR_MS);
    expect(ipc.shareWebState).toHaveBeenCalledTimes(2);
    expect(uploadsStore.get().t1?.web).toBe("pending");
  });

  it("demande vite au début puis toutes les 10 s", () => {
    expect([0, 1, 2, 3, 4, 20].map(webPollDelay)).toEqual([
      2_000, 3_000, 5_000, 8_000, 10_000, 10_000,
    ]);
  });
});

describe("ligne d'état de la fenêtre", () => {
  const upload = (over: Partial<UploadState>): UploadState => ({
    task: "t1",
    fileId: "f1",
    name: "Fin.mp4",
    bytes: 1,
    progress: 0.424,
    etaS: null,
    state: "uploading",
    link: null,
    linkError: null,
    web: "uploading",
    error: null,
    ...over,
  });

  it("dit l'envoi en pourcentage, puis la préparation, puis prête à regarder", () => {
    expect(shareStatus(upload({}))).toEqual({ kind: "uploading", percent: 42 });
    expect(shareStatus(upload({ state: "paused" }))).toEqual({ kind: "paused", percent: 42 });
    expect(shareStatus(upload({ state: "sent", web: "pending" }))).toEqual({ kind: "preparing" });
    // Le serveur peut encore dire « uploading » juste après la fin : on prépare.
    expect(shareStatus(upload({ state: "sent", web: "uploading" }))).toEqual({
      kind: "preparing",
    });
    expect(shareStatus(upload({ state: "sent", web: "ready" }))).toEqual({ kind: "ready" });
    expect(shareStatus(upload({ state: "sent", web: "failed" }))).toEqual({ kind: "failed" });
  });
});

describe("Exporter et partager", () => {
  it("se montre pour une vidéo dès que la version a des comptes, jamais pour un son seul", () => {
    expect(canExportAndShare(account(), "mp4", true)).toBe(true);
    expect(canExportAndShare(account({ signed_in: false }), "mov", true)).toBe(true);
    expect(canExportAndShare(account({ configured: false }), "mp4", true)).toBe(false);
    expect(canExportAndShare(account(), "wav", false)).toBe(false);
    expect(canExportAndShare(account(), "mp4", false)).toBe(false);
  });

  it("annonce connexion et offre avant le rendu, sans appeler le serveur", async () => {
    expect(await checkBeforeRender(account({ signed_in: false }), 1e9)).toBe(false);
    expect(shareDialogStore.get()).toMatchObject({ before: true, error: null });
    expect(
      await checkBeforeRender(account({ access: { status: "free", reason: "no_account" } }), 1e9),
    ).toBe(false);
    expect(ipc.sharePreflight).not.toHaveBeenCalled();
  });

  it("refuse avant le rendu un stockage plein d'après la taille estimée", async () => {
    const quota = refused("quota", { used: 9.4e9, limit: 1e10 });
    ipc.sharePreflight.mockRejectedValueOnce(quota);
    expect(await checkBeforeRender(account(), 812_345_678.4)).toBe(false);
    expect(ipc.sharePreflight).toHaveBeenCalledWith(812_345_678);
    expect(shareDialogStore.get()).toMatchObject({ before: true, error: quota });
  });

  it("laisse partir le rendu sans réseau (l'envoi dira ce qui bloque) ou quand tout va", async () => {
    ipc.sharePreflight.mockRejectedValueOnce(refused("network"));
    expect(await checkBeforeRender(account(), null)).toBe(true);
    expect(ipc.sharePreflight).toHaveBeenCalledWith(0);
    ipc.sharePreflight.mockResolvedValueOnce(null);
    expect(await checkBeforeRender(account(), 1e9)).toBe(true);
    expect(shareDialogStore.get()).toBeNull();
  });

  it("ouvre le partage sur le fichier rendu à la fin de l'export, pas pour un autre", async () => {
    startExportSync();
    await vi.waitFor(() => expect(listeners.queue).not.toBeNull());
    const task = (id: string, state: "waiting" | "done"): ExportTask => ({
      id,
      label: id,
      path: `/exports/${id}.mp4`,
      range: { start: 0, end: 1 },
      status:
        state === "done" ? { state, path: `/exports/${id}.mp4`, seconds: 4 } : { state: "waiting" },
    });
    shareWhenDone("a");
    listeners.queue?.({ payload: { tasks: [task("a", "waiting"), task("b", "waiting")] } });
    listeners.queue?.({ payload: { tasks: [task("a", "waiting"), task("b", "done")] } });
    await vi.advanceTimersByTimeAsync(0);
    expect(shareDialogStore.get()).toBeNull();
    listeners.queue?.({ payload: { tasks: [task("a", "done"), task("b", "done")] } });
    await vi.waitFor(() =>
      expect(shareDialogStore.get()).toMatchObject({ path: "/exports/a.mp4", task: null }),
    );
  });
});
