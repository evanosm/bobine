import { describe, expect, it } from "vitest";
import {
  actionId,
  asCall,
  asCallError,
  CallError,
  checkCloudJob,
  checkCloudRender,
  checkEncodeAppend,
  checkEncodeBegin,
  checkEncodeSession,
  checkFrames,
  checkNativeCall,
  checkNotify,
  checkNullCreate,
  checkPermission,
  checkPost,
  checkThumbnail,
  checkTransaction,
  cloudEvent,
  cloudOverall,
  failure,
  rateLimiter,
} from "./protocol";

describe("protocole des plugins", () => {
  it("n'accepte que des appels bien formés", () => {
    expect(asCall({ bobine: 1, kind: "call", id: 3, method: "project.get" })).toMatchObject({
      id: 3,
      method: "project.get",
    });
    for (const bad of [
      null,
      "x",
      { bobine: 2, kind: "call", id: 1, method: "a" },
      { bobine: 1, kind: "call", id: 1.5, method: "a" },
    ]) {
      expect(asCall(bad)).toBeNull();
    }
  });

  it("refuse une méthode sans la permission accordée à l'installation", () => {
    expect(checkPermission("project.get", [{ type: "project_read" }])).toBe("project.get");
    expect(() => checkPermission("project.dispatch", [{ type: "project_read" }])).toThrow(
      CallError,
    );
    expect(() => checkPermission("fs.read", [])).toThrow(/unknown method/);
    expect(checkPermission("ui.notify", [])).toBe("ui.notify");
    // 0.6.6 : annuler ou refaire depuis un panneau demande de pouvoir modifier le projet.
    expect(() => checkPermission("history.undo", [{ type: "project_read" }])).toThrow(CallError);
    expect(checkPermission("history.redo", [{ type: "project_write" }])).toBe("history.redo");
  });

  it("refuse l'import de fichiers et de polices, comme pour Bob", () => {
    const ok = { label: "Marqueur", commands: [{ type: "AddMarker", id: "m1", time: 0 }] };
    expect(checkTransaction(ok).label).toBe("Marqueur");
    for (const type of [
      "ImportMedia",
      "SetMediaInfo",
      "ImportFonts",
      "RelinkMedia",
      "SetEffectLut",
    ]) {
      expect(() => checkTransaction({ label: "x", commands: [{ type }] })).toThrow(/not available/);
    }
    expect(() => checkTransaction({ label: "", commands: [{ type: "AddMarker" }] })).toThrow();
    expect(() => checkTransaction({ label: "x", commands: [] })).toThrow();
    expect(() => checkTransaction({ label: "x", commands: [{}] })).toThrow(/type/);
  });

  it("borne les notifications et les appels par seconde", () => {
    expect(checkNotify({ kind: "weird", text: "  Salut " })).toEqual({
      kind: "info",
      text: "Salut",
    });
    expect(() => checkNotify({ text: "" })).toThrow();
    let t = 0;
    const allow = rateLimiter(3, () => t);
    expect([allow(), allow(), allow(), allow()]).toEqual([true, true, true, false]);
    t = 1000;
    expect(allow()).toBe(true);
  });

  it("donne au plugin un code d'erreur stable", () => {
    expect(failure(7, new CallError("permission_denied", "no"))).toEqual({
      bobine: 1,
      kind: "result",
      id: 7,
      ok: false,
      error: { code: "permission_denied", message: "no" },
    });
    expect(actionId("genez.hello", "mark")).toBe("plugin.genez.hello.mark");
  });

  it("réserve le programme natif et les images aux permissions accordées", () => {
    expect(() => checkPermission("native.call", [{ type: "project_read" }])).toThrow(
      /native_worker/,
    );
    expect(checkPermission("native.call", [{ type: "native_worker" }])).toBe("native.call");
    expect(() => checkPermission("media.frames", [{ type: "native_worker" }])).toThrow(
      /media_frames/,
    );
    expect(checkPermission("media.frames", [{ type: "media_frames" }])).toBe("media.frames");
  });

  it("donne l'image d'un média avec media:frames, hauteur bornée à 1440 px (espace de suivi plein écran)", () => {
    expect(() => checkPermission("media.thumbnail", [{ type: "project_read" }])).toThrow(
      /media_frames/,
    );
    expect(checkThumbnail({ media: "m1", time: 1.5, height: 4000 })).toEqual({
      media: "m1",
      time: 1.5,
      height: 1440,
    });
    expect(checkThumbnail({ media: "m1", time: 0, height: 4 }).height).toBe(16);
    for (const bad of [
      { time: 1, height: 90 },
      { media: "m1", time: -1, height: 90 },
      { media: "m1", time: 1, height: 1.5 },
    ]) {
      expect(() => checkThumbnail(bad)).toThrow(CallError);
    }
  });

  it("laisse un plugin parler à ses propres iframes sans permission, en JSON borné", () => {
    expect(checkPermission("plugin.post", [])).toBe("plugin.post");
    expect(checkPost({ type: "run", fps: 60 })).toEqual({ type: "run", fps: 60 });
    expect(() => checkPost({ text: "x".repeat(70_000) })).toThrow(CallError);
    expect(() => checkPost(undefined)).toThrow(CallError);
  });

  it("borne le délai d'un appel natif et refuse un nom de méthode étrange", () => {
    expect(checkNativeCall({ method: "luma", params: { a: 1 } })).toEqual({
      method: "luma",
      params: '{"a":1}',
      timeout: 60,
    });
    expect(checkNativeCall({ method: "ping", timeout: 5000 }).timeout).toBe(600);
    expect(checkNativeCall({ method: "ping", timeout: 0 }).timeout).toBe(1);
    expect(checkNativeCall({ method: "ping" }).params).toBe("null");
    for (const method of ["", "a b", "../x", "x".repeat(65), 3]) {
      expect(() => checkNativeCall({ method })).toThrow(CallError);
    }
  });

  it("demande des images d'un média ou d'un clip, taille et cadence bornées", () => {
    expect(checkFrames({ clip: "c1", width: 4000, height: 90, format: "gray", fps: 99 })).toEqual({
      media: null,
      clip: "c1",
      from: null,
      to: null,
      width: 1920,
      height: 90,
      format: "gray",
      fps: 30,
      every_frame: false,
    });
    expect(() => checkFrames({ width: 10, height: 10, format: "gray" })).toThrow(/either/);
    expect(() =>
      checkFrames({ media: "m", clip: "c", width: 10, height: 10, format: "gray" }),
    ).toThrow(/either/);
    expect(() => checkFrames({ media: "m", width: 10, height: 10, format: "png" })).toThrow(
      /format/,
    );
    expect(() =>
      checkFrames({ media: "m", from: -1, width: 10, height: 10, format: "rgba" }),
    ).toThrow(/seconds/);
    expect(() => checkFrames({ media: "m", width: 0.5, height: 10, format: "rgba" })).toThrow(
      /width/,
    );
  });

  it("rend chaque image d'un média avec every_frame, jamais d'un clip", () => {
    const request = checkFrames({
      media: "m",
      from: 1,
      to: 2,
      width: 640,
      height: 360,
      format: "rgba",
      fps: 12,
      every_frame: true,
    });
    expect(request.every_frame).toBe(true);
    expect(request.fps).toBeNull();
    expect(() =>
      checkFrames({ clip: "c", width: 10, height: 10, format: "rgba", every_frame: true }),
    ).toThrow(/every_frame/);
    expect(() =>
      checkFrames({ media: "m", width: 10, height: 10, format: "rgba", every_frame: "yes" }),
    ).toThrow(/every_frame/);
  });

  it("demande media:frames ET project:write pour un rendu", () => {
    for (const method of [
      "media.encode.begin",
      "media.encode.append",
      "media.encode.finish",
      "media.encode.cancel",
    ]) {
      expect(() => checkPermission(method, [{ type: "media_frames" }])).toThrow(/project_write/);
      expect(() => checkPermission(method, [{ type: "project_write" }])).toThrow(/media_frames/);
      expect(checkPermission(method, [{ type: "media_frames" }, { type: "project_write" }])).toBe(
        method,
      );
    }
    expect(() => checkPermission("toString", [])).toThrow(/unknown method/);
  });

  it("borne la taille, la cadence et le nom d'un rendu", () => {
    const fps = { num: 30000, den: 1001 };
    expect(checkEncodeBegin({ width: 3840, height: 2160, fps, name: " Plan 4K " })).toEqual({
      width: 3840,
      height: 2160,
      fps,
      name: "Plan 4K",
      frames: null,
    });
    expect(checkEncodeBegin({ width: 64, height: 64, fps, name: "x", frames: 300 }).frames).toBe(
      300,
    );
    const bad = [
      { width: 64, height: 64, fps, name: "x", frames: 0 },
      { width: 64, height: 64, fps, name: "x", frames: 2.5 },
      { width: 64, height: 64, fps, name: "x", frames: "300" },
      { width: 3841, height: 2160, fps, name: "x" },
      { width: 8194, height: 2160, fps, name: "x" },
      { width: 8192, height: 8192, fps, name: "x" },
      { width: 64, height: 64, fps: { num: 241, den: 1 }, name: "x" },
      { width: 64, height: 64, fps: { num: 30, den: 0 }, name: "x" },
      { width: 64, height: 64, fps, name: "  " },
    ];
    for (const params of bad) expect(() => checkEncodeBegin(params)).toThrow(CallError);
    expect(checkEncodeAppend({ session: "01JABC", raw: "out/1.raw" })).toEqual({
      session: "01JABC",
      raw: "out/1.raw",
    });
    expect(() => checkEncodeAppend({ session: "../x", raw: "a.raw" })).toThrow(/session/);
    expect(() => checkEncodeSession({})).toThrow(/session/);
    expect(() => checkEncodeAppend({ session: "01JABC", raw: "" })).toThrow(/raw/);
  });

  it("transmet au plugin le code d'erreur d'une commande native", () => {
    const timeout = asCallError({ code: "timeout", message: "no answer after 60 s" });
    expect([timeout.code, timeout.message]).toEqual(["timeout", "no answer after 60 s"]);
    expect(asCallError({ code: "Bad Code", message: "x" }).code).toBe("failed");
    expect(asCallError(new Error("boom")).code).toBe("failed");
  });

  it("crée un nul animé avec ses enfants sous la permission d'écrire le projet", () => {
    expect(checkPermission("project.null.create", [{ type: "project_write" }])).toBe(
      "project.null.create",
    );
    expect(() => checkPermission("project.null.create", [{ type: "project_read" }])).toThrow(
      CallError,
    );
    expect(
      checkNullCreate({ label: " Suivi ", at: 0, keys: [], children: ["t1"], parentAt: 30 }),
    ).toEqual({
      label: "Suivi",
      at: 0,
      duration: null,
      keys: [],
      children: ["t1"],
      parentAt: 30,
    });
    for (const bad of [
      null,
      { at: 0 },
      { label: "x" },
      { label: "x", at: -1 },
      { label: "x", at: 0.5 },
      { label: "x", at: 0, duration: 0 },
      { label: "x", at: 0, children: [3] },
      { label: "x", at: 0, keys: "k" },
    ]) {
      expect(() => checkNullCreate(bad)).toThrow(CallError);
    }
  });
});

describe("rendu cloud des plugins", () => {
  it("demande la permission cloud:render, et elle seule", () => {
    for (const method of ["cloud.render.estimate", "cloud.render.start", "cloud.render.cancel"]) {
      expect(() => checkPermission(method, [{ type: "native_worker" }])).toThrow(/cloud_render/);
      expect(checkPermission(method, [{ type: "cloud_render" }])).toBe(method);
    }
  });

  it("transmet un clip, une opération connue et ses paramètres en JSON", () => {
    expect(
      checkCloudRender({
        clip: "c1",
        op: "scaline.upscale",
        params: { model: "photo", width: 3840 },
      }),
    ).toEqual({ clip: "c1", op: "scaline.upscale", params: '{"model":"photo","width":3840}' });
    expect(() => checkCloudRender({ clip: "c1", op: "rm.rf", params: {} })).toThrow(/op is one/);
    expect(() => checkCloudRender({ clip: "", op: "smoothine.blur", params: {} })).toThrow(
      CallError,
    );
    expect(() => checkCloudRender({ clip: "c1", op: "smoothine.blur", params: [1] })).toThrow(
      /object/,
    );
    expect(() =>
      checkCloudRender({ clip: "c1", op: "smoothine.blur", params: { x: "a".repeat(70_000) } }),
    ).toThrow(/too big/);
  });

  it("n'annule qu'une tâche au nom sûr", () => {
    expect(checkCloudJob({ job: "gpu_12-a" })).toEqual({ job: "gpu_12-a" });
    expect(() => checkCloudJob({ job: "../x" })).toThrow(CallError);
    expect(() => checkCloudJob({})).toThrow(CallError);
  });

  it("relaie les nouvelles d'une tâche sous les noms du contrat", () => {
    expect(
      cloudEvent({ type: "progress", job: "j", phase: "render", progress: 0.5, eta_s: 30 }),
    ).toEqual({
      bobine: 1,
      kind: "event",
      name: "cloud.progress",
      data: { job: "j", phase: "render", progress: 0.5, eta_s: 30 },
    });
    expect(
      cloudEvent({ type: "done", job: "j", media: "m1", source_in: 1000, credits: 240 }),
    ).toMatchObject({
      name: "cloud.done",
      data: { job: "j", media: "m1", source_in: 1000, credits: 240 },
    });
    expect(
      cloudEvent({ type: "failed", job: "j", code: "cancelled", message: "x", refunded: true }),
    ).toMatchObject({ name: "cloud.failed", data: { code: "cancelled", refunded: true } });
  });

  it("donne un avancement global qui ne recule jamais d'une étape à la suivante", () => {
    expect(cloudOverall("upload", 0)).toBe(0);
    expect(cloudOverall("upload", 1)).toBeCloseTo(cloudOverall("queued", 0));
    expect(cloudOverall("render", 1)).toBeCloseTo(cloudOverall("download", 0));
    expect(cloudOverall("import", 1)).toBe(1);
    expect(cloudOverall("render", Number.NaN)).toBe(cloudOverall("render", 0));
  });
});

describe("rendu cloud : garde-fous et accord du compte (SDK 0.8.1)", () => {
  it("rend au plugin l'attente avant de relancer dans error.data", () => {
    const error = asCallError({ code: "too_many_jobs", message: "slow down", retry_after: 1200 });
    expect(error.data).toEqual({ retry_after: 1200 });
    expect(failure(7, error)).toEqual({
      bobine: 1,
      kind: "result",
      id: 7,
      ok: false,
      error: { code: "too_many_jobs", message: "slow down", data: { retry_after: 1200 } },
    });
    // Sans détail, pas de `data` (forme inchangée pour les autres erreurs).
    expect(failure(8, asCallError({ code: "consent_required", message: "accept" }))).toEqual({
      bobine: 1,
      kind: "result",
      id: 8,
      ok: false,
      error: { code: "consent_required", message: "accept" },
    });
  });

  it("donne l'entrée dans la file pendant l'attente d'une machine", () => {
    const queued = cloudEvent({
      type: "progress",
      job: "j1",
      phase: "queued",
      progress: 0,
      eta_s: null,
      queued_since: "2026-11-29T21:00:00.000Z",
    });
    expect(queued.data).toMatchObject({
      phase: "queued",
      queued_since: "2026-11-29T21:00:00.000Z",
    });
    const render = cloudEvent({
      type: "progress",
      job: "j1",
      phase: "render",
      progress: 0.5,
      eta_s: 20,
    });
    expect(render.data).not.toHaveProperty("queued_since");
  });
});
