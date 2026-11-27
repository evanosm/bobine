import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { useStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { assetsVersion, thumbnail } from "../../project/mediaAssets";
import { useProject } from "../../project/useProject";
import { flicksToSeconds } from "../../time";
import { shortTime } from "../ai/context";
import { graphicLabel } from "../timeline/timelineModel";
import { MusicIcon } from "../ui/icons";
import type { Selected } from "./PropField";

/**
 * En-tête de l'Inspector (prototype Propriétés) : la vignette du clip, son nom lisible en gros,
 * le fichier d'origine en petit. Le modèle n'a pas encore de nom de clip : on montre le nom du
 * média sans extension, en attendant « Nommer mes clips » (Bob, audit du 2026-11-24).
 * Plusieurs clips : leur nombre.
 */
export function ClipHeader({ selected, single }: { selected: Selected[]; single: boolean }) {
  const { t } = useTranslation();
  const project = useProject();
  const first = selected.find((s) => s.track.kind !== "audio") ?? selected[0];
  if (!first) return null;
  const media = mediaOf(first.clip);
  const asset = media ? project?.media.find((m) => m.id === media) : undefined;
  const file = asset ? (asset.path.split(/[\\/]/).pop() ?? asset.path) : null;
  const name = !single
    ? t("inspector.multiple", { count: selected.length })
    : file
      ? withoutExtension(file)
      : first.clip.source.type === "adjustment"
        ? t("timeline.effectLayer")
        : first.clip.source.type === "camera"
          ? t("timeline.cameraClip")
          : graphicTitle(first.clip, t("text.untitled"), t("timeline.nullClip"));
  const kind = asset?.info?.kind;
  return (
    <header className="flex items-center gap-3.5 pb-5">
      {single && media && (kind === "video" || kind === "image") && (
        <Thumb media={media} clip={first.clip} still={kind === "image"} />
      )}
      {single && kind === "audio" && (
        <span className="flex h-11 w-20 shrink-0 items-center justify-center rounded-md bg-bg text-fg-muted">
          <MusicIcon size={16} aria-hidden />
        </span>
      )}
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h2 className="truncate text-md font-semibold text-fg" title={name}>
          {name}
        </h2>
        {single && file ? (
          <p className="truncate font-mono text-2xs text-fg-muted" title={asset?.path}>
            {file} · {shortTime(flicksToSeconds(first.clip.duration))}
          </p>
        ) : (
          single && (
            <p className="text-2xs text-fg-muted">
              {shortTime(flicksToSeconds(first.clip.duration))}
            </p>
          )
        )}
      </div>
    </header>
  );
}

/** Image du clip à son milieu, ajustée sans déformation (comme la grille des Médias). */
function Thumb({ media, clip, still }: { media: string; clip: Clip; still: boolean }) {
  useStore(assetsVersion);
  const ref = useRef<HTMLCanvasElement>(null);
  const at = still ? 0 : flicksToSeconds(clip.source_in + clip.duration / 2);
  const image = thumbnail(media, at, 1);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    if (!image) return;
    const scale = Math.max(canvas.width / image.width, canvas.height / image.height);
    const w = image.width * scale;
    const h = image.height * scale;
    ctx.drawImage(image, (canvas.width - w) / 2, (canvas.height - h) / 2, w, h);
  }, [image]);
  return (
    <canvas
      ref={ref}
      width={128}
      height={72}
      aria-hidden
      className="h-11 w-20 shrink-0 rounded-md bg-bg outline outline-1 -outline-offset-1 outline-border"
    />
  );
}

function withoutExtension(file: string): string {
  const dot = file.lastIndexOf(".");
  return dot > 0 ? file.slice(0, dot) : file;
}

/** Titre d'un clip texte (son début), d'un objet nul (0.5) ou d'une forme (0.6-B), à défaut de nom de fichier. */
function graphicTitle(clip: Clip, untitled: string, nullName: string): string {
  if (clip.source.type === "text") return clip.source.text.split("\n")[0] || untitled;
  if (clip.source.type === "null") return nullName;
  return graphicLabel(clip) || clip.id;
}
