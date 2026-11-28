import { type SelectionGroups, sectionId } from "./inspectorSections";
import type { PropContext } from "./PropField";
import { ShapeSection } from "./ShapeSection";
import { TextAnimationSection } from "./TextAnimationSection";

/**
 * Onglet Forme (Scène) : géométrie, remplissage, contour d'UNE forme (0.6). La nature est déjà
 * dans l'en-tête : pas de titre en plus. Un texte a ses onglets (`TextInspector`, `TextAnimation`).
 */
export function StyleSection({
  groups,
  context,
}: {
  groups: SelectionGroups;
  context: PropContext;
}) {
  const shape = groups.videos.find((s) => s.clip.id === groups.shapes[0]?.id);
  if (shape?.clip.source.type !== "shape") return null;
  return (
    <section data-section={sectionId("style")} className="flex flex-col pb-4">
      <ShapeSection target={shape} context={context} />
    </section>
  );
}

/** Animateurs, tracé et préréglages d'un texte seul (rien pour plusieurs). */
export function TextAnimation({
  groups,
  context,
}: {
  groups: SelectionGroups;
  context: PropContext;
}) {
  const { texts } = groups;
  const target =
    texts.length === 1 ? groups.videos.find((s) => s.clip.id === texts[0]?.id) : undefined;
  return target ? <TextAnimationSection target={target} context={context} /> : null;
}
