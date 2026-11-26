import { useTranslation } from "react-i18next";
import { Section } from "../ui/Section";
import { GraphEditor } from "./GraphEditor";
import { SelectedEasing } from "./SelectedEasing";

/**
 * Panneau Courbe (V5, layout Keyframes) : l'easing des keyframes choisies, en grand (vue
 * simple). Les mêmes outils restent dans le popover de la timeline et l'onglet Animation de
 * l'Inspector. En Expert : la valeur dans le temps (`GraphEditor`).
 */
export function CurvePanel() {
  const { t } = useTranslation();
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
      <SelectedEasing large />
      <Section id="keyframes.graph" title={t("keyframes.graph.title")} level="expert">
        <GraphEditor />
      </Section>
    </div>
  );
}
