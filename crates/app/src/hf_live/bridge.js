// Aperçu en direct des compositions HyperFrames (0.9, `hf_live.rs`), injecté en tête de la page AVANT le moteur de
// page d'HyperFrames : réglages du clip lus dans l'adresse (`#v=<json>`, lus par le moteur dans `__hfVariables`), puis
// deux fonctions appelées par Bobine (protocole DevTools) : la page est-elle prête, et se placer à un instant.
(() => {
  try {
    const hash = location.hash.startsWith("#v=") ? decodeURIComponent(location.hash.slice(3)) : "{}";
    const values = JSON.parse(hash);
    if (values && typeof values === "object" && !Array.isArray(values)) window.__hfVariables = values;
  } catch {
    // Réglages illisibles : la page garde ses valeurs par défaut.
  }
  const timeline = () => {
    const timelines = window.__timelines;
    return timelines && (timelines.root ?? Object.values(timelines)[0]);
  };
  // Prête quand la page est chargée, ses polices aussi, et que son animation existe.
  window.__bobineReady = async () => {
    if (document.readyState !== "complete") return false;
    await document.fonts.ready;
    return Boolean(window.__player?.renderSeek || timeline());
  };
  window.__bobineSeek = (seconds) => {
    if (window.__player?.renderSeek) {
      window.__player.renderSeek(seconds);
      return true;
    }
    const root = timeline();
    if (!root) return false;
    root.seek(seconds, false);
    return true;
  };
})();
