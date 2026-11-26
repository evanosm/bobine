import { useTranslation } from "react-i18next";
import { useStats } from "../viewer/useStats";

/**
 * Mesures de lecture et de mémoire (budgets de knowledge/01). Panneau à part depuis le M3 :
 * il ne recouvre plus l'image du viewer.
 */
export function StatsPanel() {
  const { t, i18n } = useTranslation();
  const stats = useStats(500);
  if (!stats) return null;
  // Formats localisés : virgule décimale en français (knowledge/01).
  const num = (value: number | null, digits = 0) =>
    value == null
      ? "–"
      : new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(value);
  const p = stats.playback;
  const quality = {
    auto: t("viewer.quality.auto"),
    full: t("viewer.quality.full"),
    half: t("viewer.quality.half"),
    quarter: t("viewer.quality.quarter"),
  }[p.quality];
  // Part du cadre composée pour la dernière image (< 100 % quand la lecture est allégée).
  const scale = `${num((p.render_scale ?? 1) * 100)} %`;
  const rows: [string, string, boolean?][] = [
    // À l'arrêt, le viewer ne redessine que si quelque chose change : pas de cadence à montrer.
    [t("stats.displayFps"), p.playing ? `${num(p.display_fps, 1)} fps` : t("stats.idle")],
    [t("stats.position"), `${num(p.position_seconds, 2)} s`],
    [t("stats.resolution"), `${quality} · ${scale}`],
    [t("stats.slowFrames"), num(p.slow_frames), p.slow_frames > 0],
    [
      t("stats.frameCpu"),
      p.timed_frames > 0 ? `${num(p.frame_cpu_ms_avg, 1)} / ${num(p.frame_budget_ms, 1)} ms` : "–",
    ],
    [t("stats.layers"), num(p.layers)],
    [t("stats.decoded"), num(p.decoded_frames)],
    [t("stats.presented"), num(p.presented_frames)],
    [t("stats.dropped"), num(p.dropped_frames), p.dropped_frames > 0],
    [t("stats.late"), num(p.late_frames)],
    [t("stats.proxyLayers"), p.use_proxies ? num(p.proxy_layers) : t("stats.proxiesOff")],
    [t("stats.frameCache"), `${num(p.frame_cache_mb)} ${t("units.mb")}`],
    [t("stats.seek"), (p.last_seek_ms ?? 0) > 0 ? `${num(p.last_seek_ms)} ms` : "–"],
    [t("stats.decoder"), p.duration_seconds === 0 ? "–" : (p.hw_accel ?? t("stats.software"))],
    [t("stats.clock"), p.audio_clock ? t("stats.clockAudio") : t("stats.clockWall")],
    [t("stats.audioLatency"), p.audio_clock ? `${num(p.audio_latency_ms, 1)} ms` : "–"],
    [t("stats.audioUnderruns"), num(p.audio_underruns)],
    [t("stats.gpu"), p.gpu],
    [t("stats.memory"), `${num(stats.memory_mb)} ${t("units.mb")}`],
    [t("stats.launch"), `${num(stats.launch_to_ui_ready_ms)} ms`],
  ];
  return (
    <dl className="tabular grid min-h-0 flex-1 auto-rows-min grid-cols-[auto_1fr] gap-x-4 gap-y-1 overflow-y-auto px-3 py-2 text-sm">
      {rows.map(([label, value, alert]) => (
        <div key={label} className="contents">
          <dt className="text-fg-muted">{label}</dt>
          <dd className={`truncate text-right ${alert ? "text-warning" : "text-fg"}`} title={value}>
            {value}
          </dd>
        </div>
      ))}
    </dl>
  );
}
