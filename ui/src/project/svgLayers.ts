import { commands, type Project } from "../bindings";
import i18n, { tk } from "../i18n";
import { notify } from "../lib/notifications";
import { selectionStore } from "../state/selection";
import { mediaOf } from "./clipSource";
import { findClip } from "./keyframes";
import { activeSequence, projectStore } from "./useProject";

/**
 * Images vectorielles (0.6-D). Un SVG entier (pas déjà un calque seul) à au moins deux calques
 * se décompose : un clip par calque, formes animables quand les tracés s'y prêtent, tous
 * rattachés à un nul (`crates/app/src/svg_import.rs`, une seule étape d'annulation).
 */
export function canDecomposeSvg(project: Project | null, clipId: string | undefined): boolean {
  if (!project || !clipId) return false;
  const clip = findClip(activeSequence(project), clipId);
  if (!clip || clip.props.svg_layer != null) return false;
  const media = mediaOf(clip);
  const asset = media ? project.media.find((m) => m.id === media) : undefined;
  return (asset?.vector?.layers ?? 0) >= 2;
}

/** Le clip sélectionné seul, s'il se décompose. */
function selectedSvgClip(): string | null {
  const clips = selectionStore.get().clips;
  const only = clips.length === 1 ? clips[0] : undefined;
  return only && canDecomposeSvg(projectStore.get().project, only) ? only : null;
}

export function canDecomposeSelection(): boolean {
  return selectedSvgClip() !== null;
}

export async function decomposeSelectedSvg(): Promise<void> {
  const clip = selectedSvgClip();
  if (!clip) return;
  try {
    const count = await commands.decomposeSvgClip(clip, i18n.t("history.decomposeSvg"));
    notify("ok", i18n.t("svgLayers.done", { count }));
  } catch (error) {
    const code =
      typeof error === "object" && error !== null && "code" in error
        ? String((error as { code: unknown }).code)
        : "refused";
    notify("error", tk(`svgLayers.errors.${code}`));
  }
}
