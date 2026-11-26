import { useTranslation } from "react-i18next";
import type { Sequence } from "../../bindings";
import { Section } from "../ui/Section";
import { type SelectionGroups, sectionId } from "./inspectorSections";
import type { PropContext } from "./PropField";
import { TextAnimationSection } from "./TextAnimationSection";
import { TextInspector } from "./TextInspector";

/**
 * Section Style : ce qui fait l'apparence d'un texte (V3), puis son animation (0.3, un seul
 * texte à la fois : animateurs, tracé, préréglages).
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
  const { texts } = groups;
  const textTarget =
    texts.length === 1 ? groups.videos.find((s) => s.clip.id === texts[0]?.id) : undefined;
  return (
    <Section id={sectionId("style")} title={t("inspector.text")}>
      <TextInspector clips={texts} sequence={sequence} />
      {textTarget && <TextAnimationSection target={textTarget} context={context} />}
    </Section>
  );
}
