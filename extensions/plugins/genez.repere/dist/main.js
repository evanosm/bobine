// Repère : plugin d'exemple de Bobine (lot P2). Il tourne dans une iframe isolée : pas de Tauri,
// pas de réseau, pas de DOM de l'app. Il ne parle à Bobine que par messages (protocole 1), ce que
// fera `@bobine/plugin-sdk` ; ce petit client en montre le principe sans dépendance.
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
    if (!message || message.bobine !== 1) return;
    if (message.kind === "result") {
      const pending = waiting.get(message.id);
      waiting.delete(message.id);
      if (!pending) return;
      if (message.ok) pending.resolve(message.value);
      else pending.reject(new Error(`${message.error.code}: ${message.error.message}`));
    }
    if (message.kind === "event" && message.name === "command" && message.data.id === "mark") {
      mark().catch((error) => call("ui.notify", { kind: "error", text: String(error.message) }));
    }
  });

  /** Pose un marqueur à la tête de lecture, de la couleur réglée. */
  async function mark() {
    const [{ playhead }, settings] = await Promise.all([call("selection.get"), call("settings.get")]);
    const id = `repere-${Date.now().toString(36)}`;
    await call("project.dispatch", {
      label: "Poser un repère",
      commands: [
        {
          type: "AddMarker",
          marker: {
            id,
            time: Math.round(playhead * FLICKS_PER_SECOND),
            duration: 0,
            label: "Repère",
            color: settings.color,
            author: null,
            resolved: false,
          },
        },
      ],
    });
  }
})();
