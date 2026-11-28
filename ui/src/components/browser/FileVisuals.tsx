import { type MouseEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import type { DirEntry, FileInfo } from "../../bindings";
import { fileAssetsVersion, fileThumbnail, waveformOf } from "../../browser/fileAssets";
import { isPreviewing, playPreview, previewStore, stopPreview } from "../../browser/preview";
import { useStore } from "../../lib/store";
import { themeVersionStore } from "../../styles/theme";
import { DocumentIcon, FilmIcon, FolderIcon, ImageIcon, MusicIcon } from "../ui/icons";

/** Icône d'un fichier ou d'un dossier, teintée par genre (couleurs des clips). */
export function FileGlyph({ entry, size = 16 }: { entry: DirEntry; size?: number }) {
  if (entry.is_dir) {
    return <FolderIcon size={size} className="text-fg-muted" aria-hidden />;
  }
  switch (entry.kind) {
    case "video":
      return <FilmIcon size={size} className="text-clip-video" aria-hidden />;
    case "audio":
      return <MusicIcon size={size} className="text-clip-audio" aria-hidden />;
    case "image":
      return <ImageIcon size={size} className="text-clip-graphic" aria-hidden />;
    default:
      return <DocumentIcon size={size} className="text-fg-subtle" aria-hidden />;
  }
}

/** Couleur d'un jeton CSS, lue une fois (le canvas ne comprend pas `var(...)`). */
function cssColor(element: Element, token: string): string {
  return getComputedStyle(element).getPropertyValue(token).trim() || "currentColor";
}

/**
 * Forme d'onde d'un son (niveaux 0..255 venus de Rust) avec la tête de préécoute. Survol :
 * écoute à partir de l'endroit survolé (passer des bruitages en revue sans cliquer) ; clic :
 * écoute depuis ce point. Quitter la forme d'onde arrête une écoute lancée au survol.
 */
export function Waveform({
  path,
  durationMs,
  className = "",
  hoverToPlay = true,
}: {
  path: string;
  durationMs: number;
  className?: string;
  hoverToPlay?: boolean;
}) {
  useStore(fileAssetsVersion);
  const colors = useStore(themeVersionStore);
  const preview = useStore(previewStore);
  const levels = waveformOf(path);
  const canvas = useRef<HTMLCanvasElement>(null);
  const hoverStarted = useRef(false);
  const lastPlay = useRef(0);
  const playing = isPreviewing(preview, path);
  const progress =
    playing && preview.durationMs > 0 ? Math.min(1, preview.positionMs / preview.durationMs) : -1;

  // biome-ignore lint/correctness/useExhaustiveDependencies: `colors` change les variables lues
  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const ratio = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(el.clientWidth * ratio));
    const height = Math.max(1, Math.round(el.clientHeight * ratio));
    if (el.width !== width) el.width = width;
    if (el.height !== height) el.height = height;
    ctx.clearRect(0, 0, width, height);
    if (!levels) return;
    const base = cssColor(el, "--color-waveform");
    const played = cssColor(el, "--color-accent");
    const bars = Math.max(1, Math.floor(width / (2 * ratio)));
    const barWidth = Math.max(1, ratio);
    for (let i = 0; i < bars; i++) {
      const index = Math.floor((i / bars) * levels.length);
      const level = (levels[index] ?? 0) / 255;
      const h = Math.max(ratio, level * height);
      const x = (i / bars) * width;
      ctx.fillStyle = progress >= 0 && i / bars <= progress ? played : base;
      ctx.fillRect(x, (height - h) / 2, barWidth, h);
    }
  }, [levels, progress, colors]);

  const at = (e: PointerEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width)));
  };
  const onMove = (e: PointerEvent<HTMLElement>) => {
    if (!hoverToPlay || e.pointerType !== "mouse" || e.buttons !== 0 || durationMs <= 0) return;
    const now = performance.now();
    // Un ordre de lecture toutes les 160 ms au plus : on entend le son, pas un crépitement.
    if (now - lastPlay.current < 160) return;
    lastPlay.current = now;
    hoverStarted.current = true;
    playPreview(path, at(e) * durationMs);
  };
  const onLeave = () => {
    if (hoverStarted.current && isPreviewing(previewStore.get(), path)) stopPreview();
    hoverStarted.current = false;
  };
  const onClick = (e: MouseEvent<HTMLElement>) => {
    e.stopPropagation();
    hoverStarted.current = false;
    const box = e.currentTarget.getBoundingClientRect();
    const fraction = Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width)));
    playPreview(path, fraction * durationMs);
  };

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: aperçu à la souris ; au clavier, Espace joue le fichier sélectionné
    // biome-ignore lint/a11y/useKeyWithClickEvents: même raison (Espace et flèches dans la liste)
    <span
      data-waveform
      className={`relative block ${className}`}
      onPointerMove={onMove}
      onPointerLeave={onLeave}
      onClick={onClick}
    >
      {!levels && (
        <span aria-hidden className="skeleton absolute inset-y-1/3 inset-x-0 rounded-sm" />
      )}
      <canvas ref={canvas} aria-hidden className="block size-full" />
    </span>
  );
}

/**
 * Vignette d'une image ou d'une vidéo. Vidéo : au survol, l'image suit la souris dans le
 * fichier (scrub, 24 positions mises en cache).
 */
export function Thumb({
  entry,
  info,
  height,
  className = "",
  scrub = true,
}: {
  entry: DirEntry;
  info: FileInfo | undefined;
  /** Hauteur affichée en pixels CSS (la vignette est demandée au double pour un écran Retina). */
  height: number;
  className?: string;
  scrub?: boolean;
}) {
  useStore(fileAssetsVersion);
  const [hover, setHover] = useState<number | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const duration = info?.duration_ms ?? 0;
  const isVideo = (info?.kind ?? entry.kind) === "video";
  const pixels = Math.min(256, Math.round(height * Math.min(2, window.devicePixelRatio || 1)));
  const step = Math.max(100, duration / 24);
  const poster = Math.min(1000, duration / 2);
  const wanted = isVideo && hover != null ? Math.floor((hover * duration) / step) * step : poster;
  const image =
    (info?.readable ?? true)
      ? (fileThumbnail(entry.path, isVideo ? wanted : 0, pixels) ??
        (isVideo ? fileThumbnail(entry.path, poster, pixels) : null))
      : null;

  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx || !image) return;
    el.width = image.width;
    el.height = image.height;
    ctx.drawImage(image, 0, 0);
  }, [image]);

  const onMove = (e: PointerEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    setHover(Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width))));
  };
  return (
    <span
      className={`relative flex items-center justify-center overflow-hidden rounded-sm bg-bg ${className}`}
      onPointerMove={scrub && isVideo ? onMove : undefined}
      onPointerLeave={scrub && isVideo ? () => setHover(null) : undefined}
    >
      {image ? (
        <canvas ref={canvas} aria-hidden className="max-h-full max-w-full object-contain" />
      ) : info && !info.readable ? (
        <FileGlyph entry={entry} size={20} />
      ) : (
        <span aria-hidden className="skeleton absolute inset-0" />
      )}
      {isVideo && hover != null && duration > 0 && (
        <span
          aria-hidden
          className="absolute inset-x-0 bottom-0 h-0.5 origin-left bg-accent"
          style={{ transform: `scaleX(${hover})` }}
        />
      )}
    </span>
  );
}
