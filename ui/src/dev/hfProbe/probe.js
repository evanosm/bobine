// Essai 0.9 (lot 1), dans la page d'un plan HF : recale la timeline sur la tête de lecture (postMessage depuis une
// iframe, ou `__probeSeek` évalué par Rust dans une webview à part), mesure le coût d'un recalage (seek + image
// suivante) et la cadence de la page. Iframe : mesures renvoyées au parent chaque seconde ; webview à part : affichées
// dans la page (médianes et pires secondes de lecture). Copié à côté de la page par `scripts/hf-probe.sh`.
(() => {
  let wanted = null;
  let shown = null;
  let playing = false;
  let costs = [];
  let frames = 0;
  let seeks = 0;
  const timeline = () =>
    window.__timelines && (window.__timelines.root ?? Object.values(window.__timelines)[0]);
  const seek = (t) => {
    const w = window;
    if (w.__player?.renderSeek) return w.__player.renderSeek(t);
    if (w.__hf?.seek) return w.__hf.seek(t);
    timeline()?.seek(t, false);
  };
  const receive = (t, isPlaying) => {
    // Rush plus long que le plan : on reboucle, sinon les recalages après la fin ne coûtent rien.
    wanted = t % (timeline()?.duration() || Number.POSITIVE_INFINITY);
    playing = isPlaying;
  };
  window.__probeSeek = receive;
  addEventListener("message", (e) => {
    if (e.source === parent && parent !== window && e.data?.hf === "seek")
      receive(e.data.t, e.data.playing);
  });
  const tick = () => {
    frames++;
    if (wanted != null && wanted !== shown) {
      const t0 = performance.now();
      seek(wanted);
      shown = wanted;
      seeks++;
      requestAnimationFrame(() => costs.push(performance.now() - t0));
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  const samples = [];
  const summary = (key) => {
    const values = samples.map((s) => s[key]).sort((a, b) => a - b);
    return `${values[Math.floor(values.length / 2)]} / ${key === "p95" ? values.at(-1) : values[0]}`;
  };
  setInterval(() => {
    const sorted = costs.sort((a, b) => a - b);
    const q = (p) =>
      +(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))] ?? 0).toFixed(1);
    const sample = { playing, raf: frames, seeks, median: q(0.5), p95: q(0.95) };
    costs = [];
    frames = 0;
    seeks = 0;
    if (parent !== window) return parent.postMessage({ hf: "stats", ...sample }, "*");
    if (!playing) return;
    samples.push(sample);
    let out = document.getElementById("hf-probe-stats");
    if (!out) {
      out = document.createElement("pre");
      out.id = "hf-probe-stats";
      out.style.cssText =
        "position:fixed;left:8px;bottom:8px;z-index:99999;margin:0;padding:8px;background:#000c;color:#fff;font:24px monospace";
      document.documentElement.append(out);
    }
    out.textContent = `s ${samples.length}  raf ${summary("raf")}  seeks ${summary("seeks")}\ncoût ${summary("median")}  p95 ${summary("p95")}`;
  }, 1000);
})();
