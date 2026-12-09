import { useEffect, useRef, useState } from "react";
import { useStats } from "../../components/viewer/useStats";
import { frameRect, viewerViewStore } from "../../components/viewer/viewerView";
import { useStore } from "../../lib/store";
import { playheadStore } from "../../project/playhead";

/**
 * Essai 0.9 (lot 1), développement seulement : un plan HF de court-viral dans une iframe isolée
 * (`sandbox={import.meta.env.VITE_HF_PROBE_SAME ? "allow-scripts allow-same-origin" : "allow-scripts"}`, origine opaque, postMessage seul) posée sur le cadre de l'image wgpu,
 * recalée sur la tête de lecture. Badge : cadence du moteur, cadence de l'iframe, coût d'un recalage.
 * `scripts/hf-probe.sh` puis `VITE_HF_PROBE=band-overlay.html just dev`.
 */
export function HfProbe({
  page,
  size,
  canvas,
}: {
  page: string;
  size: { width: number; height: number };
  canvas: { width: number; height: number };
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const view = useStore(viewerViewStore);
  const engine = useEngineFps();
  const engineNow = useRef(engine);
  engineNow.current = engine;
  // Une ligne par seconde de lecture ; le badge montre médianes et pires valeurs sur toute la session.
  const samples = useRef<Sample[]>([]);
  const [probe, setProbe] = useState<Record<string, unknown>>({});

  useEffect(() => {
    // Cadence de la page principale, comparée à celle de l'iframe.
    let hostFrames = 0;
    let loop = requestAnimationFrame(function count() {
      hostFrames++;
      loop = requestAnimationFrame(count);
    });
    const post = () => {
      const { seconds, playing } = playheadStore.get();
      frame.current?.contentWindow?.postMessage({ hf: "seek", t: seconds, playing }, "*");
    };
    const onMessage = (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow || e.data?.hf !== "stats") return;
      if (!e.data.playing) {
        hostFrames = 0;
        return;
      }
      samples.current.push({ ...e.data, engine: engineNow.current.presented, host: hostFrames });
      hostFrames = 0;
      setProbe(summary(samples.current));
    };
    window.addEventListener("message", onMessage);
    const unsubscribe = playheadStore.subscribe(post);
    return () => {
      unsubscribe();
      cancelAnimationFrame(loop);
      window.removeEventListener("message", onMessage);
    };
  }, []);

  if (size.width === 0) return null;
  const rect = frameRect({ x: 0, y: 0, ...size }, canvas, view, window.devicePixelRatio);
  return (
    <>
      <iframe
        ref={frame}
        title="hf-probe"
        sandbox={
          import.meta.env.VITE_HF_PROBE_SAME ? "allow-scripts allow-same-origin" : "allow-scripts"
        }
        src={`/hf-probe/${page}`}
        className="pointer-events-none absolute border-0"
        style={{
          left: rect.x,
          top: rect.y,
          width: canvas.width,
          height: canvas.height,
          transform: `scale(${rect.width / canvas.width})`,
          transformOrigin: "0 0",
          colorScheme: "normal",
        }}
      />
      <pre className="pointer-events-none absolute top-2 left-2 bg-black/70 p-2 text-white text-xs">
        {JSON.stringify(probe, null, 1)}
      </pre>
    </>
  );
}

/** Images présentées et perdues par le moteur sur la dernière seconde. */
function useEngineFps() {
  const stats = useStats(1000);
  const last = useRef({ presented: 0, dropped: 0 });
  const [fps, setFps] = useState({ presented: 0, dropped: 0 });
  useEffect(() => {
    if (!stats) return;
    const { presented_frames, dropped_frames } = stats.playback;
    setFps({
      presented: presented_frames - last.current.presented,
      dropped: dropped_frames - last.current.dropped,
    });
    last.current = { presented: presented_frames, dropped: dropped_frames };
  }, [stats]);
  return fps;
}

type Sample = {
  engine: number;
  host: number;
  raf: number;
  seeks: number;
  median: number;
  p95: number;
};

/** Médianes et pires secondes : images du moteur, images de l'iframe, recalages, coût d'un recalage (ms). */
function summary(all: Sample[]) {
  const pick = (key: keyof Sample) => {
    const values = all.map((s) => s[key]).sort((a, b) => a - b);
    return {
      median: values[Math.floor(values.length / 2)],
      worst: key === "p95" ? values.at(-1) : values[0],
    };
  };
  return {
    seconds: all.length,
    engine: pick("engine"),
    host: pick("host"),
    raf: pick("raf"),
    seeks: pick("seeks"),
    cost: pick("median"),
    p95: pick("p95"),
  };
}
