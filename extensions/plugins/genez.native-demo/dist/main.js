// Démo native : plugin d'exemple de Bobine (lot P4). La logique tourne dans une iframe isolée (pas de
// Tauri, pas de réseau, pas de fichiers) ; le calcul est fait par son programme natif (`worker/`), que
// Bobine lance hors de son processus. Le plugin demande les images à Bobine (`media.frames`), qui les
// décode et les écrit dans le dossier de travail du worker, puis passe leur nom au worker (`native.call`).
(() => {
  const FLICKS_PER_SECOND = 705600000;
  let next = 1;
  const waiting = new Map();

  /** Appelle une méthode de Bobine et attend sa réponse. */
  function call(method, params) {
    const id = next++;
    window.parent.postMessage({ bobine: 1, kind: "call", id, method, params }, "*");
    return new Promise((resolve, reject) => waiting.set(id, { resolve, reject }));
  }

  window.addEventListener("message", (event) => {
    if (event.source !== window.parent) return;
    const message = event.data;
    if (message?.bobine !== 1) return;
    if (message.kind === "result") {
      const pending = waiting.get(message.id);
      waiting.delete(message.id);
      if (!pending) return;
      if (message.ok) pending.resolve(message.value);
      else pending.reject(new Error(`${message.error.code}: ${message.error.message}`));
    }
    if (message.kind === "event" && message.name === "command") {
      const run = message.data.id === "luma" ? measure : message.data.id === "ping" ? ping : null;
      run?.().catch((error) => call("ui.notify", { kind: "error", text: String(error.message) }));
    }
  });

  async function ping() {
    const answer = await call("native.call", { method: "ping", timeout: 10 });
    await call("ui.notify", { kind: "ok", text: `le programme natif répond « ${answer} »` });
  }

  /** Le clip sélectionné, sinon le clip vidéo sous la tête de lecture. */
  async function chosenClip() {
    const { clips, playhead } = await call("selection.get");
    if (clips[0]) return clips[0];
    const project = await call("project.get");
    const sequence = project.sequences.find((s) => s.id === project.active_sequence);
    const at = Math.round(playhead * FLICKS_PER_SECOND);
    for (const track of sequence?.tracks ?? []) {
      if (track.kind !== "video") continue;
      const clip = track.clips.find(
        (c) =>
          c.source.type === "media" && c.timeline_start <= at && at < c.timeline_start + c.duration,
      );
      if (clip) return clip.id;
    }
    return null;
  }

  /** Luminosité moyenne du clip choisi : 8 images par seconde, en niveaux de gris, 320 px. */
  async function measure() {
    const clip = await chosenClip();
    if (!clip) {
      await call("ui.notify", {
        kind: "info",
        text: "choisis d'abord un clip vidéo, ou place la tête de lecture sur un clip",
      });
      return;
    }
    const frames = await call("media.frames", {
      clip,
      width: 320,
      height: 320,
      format: "gray",
      fps: 8,
    });
    const result = await call("native.call", {
      method: "luma",
      params: { header: frames.header },
      timeout: 120,
    });
    const percent = Math.round(result.luma * 100);
    await call("ui.notify", {
      kind: "ok",
      text: `luminosité moyenne ${percent} % sur ${result.frames} images`,
    });
  }
})();
