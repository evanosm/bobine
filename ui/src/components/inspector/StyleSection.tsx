import { useTranslation } from "react-i18next";
import type { Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { Section } from "../ui/Section";
import { type SelectionGroups, sectionId } from "./inspectorSections";
import type { PropContext } from "./PropField";
import { ShapeSection } from "./ShapeSection";
import { TextAnimationSection } from "./TextAnimationSection";
import { TextInspector } from "./TextInspector";

/**
 * Section Style : ce qui fait l'apparence d'un texte (V3), puis son animation (0.3, un seul
 * texte à la fois : animateurs, tracé, préréglages) ; ou celle d'une forme (0.6, une à la fois).
 */
export function StyleSection({
  groups,
  sequence,
  context,
}: {
  groups: SelectionGroups;
  sequence: Sequence;
  context: PropContext;
}) {
  const { t } = useTranslation();
  const { texts, shapes } = groups;
  if (texts.length === 0) {
    const shape = groups.videos.find((s) => s.clip.id === shapes[0]?.id);
    if (shape?.clip.source.type !== "shape") return null;
    return (
      <Section id={sectionId("style")} title={tk(`shape.kinds.${shape.clip.source.geometry.kind}`)}>
        <ShapeSection target={shape} context={context} />
      </Section>
    );
  }
  const textTarget =
    texts.length === 1 ? groups.videos.find((s) => s.clip.id === texts[0]?.id) : undefined;
  return (
    <Section id={sectionId("style")} title={t("inspector.text")}>
      <TextInspector clips={texts} sequence={sequence} />
      {textTarget && <TextAnimationSection target={textTarget} context={context} />}
    </Section>
  );
}
