// Panneau du plugin Repère : la liste des repères de la séquence et un bouton pour en poser un.
// Même isolation que la logique (iframe à origine opaque, CSP du plugin) ; même protocole.
(() => {
  const FLICKS_PER_SECOND = 705600000;
  let next = 1;
  const waiting = new Map();

  function call(method, params) {
    const id = next++;
    window.parent.postMessage({ bobine: 1, kind: "call", id, method, params }, "*");
    return new Promise((resolve, reject) => waiting.set(id, { resolve, reject }));
  }

  window.addEventListener("message", (event) => {
    if (event.source !== window.parent) return;
    const m = event.data;
    if (!m || m.bobine !== 1) return;
    if (m.kind === "result") {
      const pending = waiting.get(m.id);
      waiting.delete(m.id);
      if (pending) (m.ok ? pending.resolve(m.value) : pending.reject(new Error(m.error.message)));
    }
    if (m.kind === "event" && m.name === "theme") applyTheme(m.data);
    if (m.kind === "event" && m.name === "project") void refresh();
  });

  /** Couleurs du thème de Bobine, posées sur les variables de ce panneau. */
  function applyTheme(theme) {
    const t = theme.tokens;
    const root = document.documentElement.style;
    root.setProperty("--fg", t["--color-fg"]);
    root.setProperty("--muted", t["--color-fg-muted"]);
    root.setProperty("--raised", t["--color-surface-raised"]);
    root.setProperty("--accent", t["--color-accent-solid"]);
    root.setProperty("--accent-fg", t["--color-accent-fg"]);
    root.setProperty("--radius", t["--radius-md"]);
    document.documentElement.style.colorScheme = theme.mode;
  }

  function timecode(flicks) {
    const total = Math.max(0, Math.round(flicks / FLICKS_PER_SECOND));
    const m = Math.floor(total / 60);
    const s = String(total % 60).padStart(2, "0");
    return `${m}:${s}`;
  }

  async function refresh() {
    const project = await call("project.get");
    const sequence = project?.sequences.find((s) => s.id === project.active_sequence);
    const markers = [...(sequence?.markers ?? [])].sort((a, b) => a.time - b.time);
    const list = document.getElementById("list");
    list.replaceChildren(
      ...markers.map((marker) => {
        const item = document.createElement("li");
        const label = document.createElement("span");
        label.textContent = marker.label || "Repère";
        const time = document.createElement("span");
        time.className = "muted";
        time.textContent = timecode(marker.time);
        item.append(label, time);
        return item;
      }),
    );
    document.getElementById("count").textContent =
      markers.length === 0 ? "Aucun repère pour l'instant." : `${markers.length} repère(s)`;
  }

  document.getElementById("mark").addEventListener("click", async () => {
    const [{ playhead }, settings] = await Promise.all([call("selection.get"), call("settings.get")]);
    await call("project.dispatch", {
      label: "Poser un repère",
      commands: [
        {
          type: "AddMarker",
          marker: {
            id: `repere-${Date.now().toString(36)}`,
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
  });

  void call("theme.get").then(applyTheme);
  void refresh();
})();
