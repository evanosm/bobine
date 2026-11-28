import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { assetsVersion, thumbnail } from "../../project/mediaAssets";
import { useProject } from "../../project/useProject";
import { flicksToSeconds } from "../../time";
import { shortTime } from "../ai/context";
import { graphicLabel } from "../timeline/timelineModel";
import { MusicIcon } from "../ui/icons";
import type { InspectorKind } from "./inspectorSections";
import type { Selected } from "./PropField";

/**
 * En-tête de l'Inspector (Scène) : la vignette du clip, son nom et sa nature sur UNE ligne, sans
 * légende dessous (fichier et durée au survol du nom). Le modèle n'a pas encore de nom de clip :
 * le nom du média sans extension, le début d'un texte. Plusieurs clips : leur nombre.
 */
export function ClipHeader({
  selected,
  single,
  kind,
}: {
  selected: Selected[];
  single: boolean;
  kind: InspectorKind;
}) {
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
  const kindName = tk(`inspector.kinds.${kind}`);
  const duration = shortTime(flicksToSeconds(first.clip.duration));
  const hover = single ? [file, duration].filter(Boolean).join(" · ") : undefined;
  return (
    <header className="flex h-11 items-center gap-3 pb-3">
      {single && media && (kind === "video" || kind === "image") && (
        <Thumb media={media} clip={first.clip} still={kind === "image"} />
      )}
      {single && kind === "audio" && (
        <span className="flex h-8 w-12 shrink-0 items-center justify-center rounded-sm bg-bg text-fg-muted">
          <MusicIcon size={14} aria-hidden />
        </span>
      )}
      <h2 className="min-w-0 flex-1 truncate text-md font-semibold text-fg" title={hover}>
        {name}
      </h2>
      {/* Nature du clip, sauf quand le nom la dit déjà (caméra, calque d'effets). */}
      {kindName !== name && (
        <span className="shrink-0 font-mono text-2xs text-fg-subtle">{kindName}</span>
      )}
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
      className="h-8 w-12 shrink-0 rounded-sm bg-bg outline outline-1 -outline-offset-1 outline-border"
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
