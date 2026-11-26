import { ErrorBoundary } from "../components/ErrorBoundary";
import type { PanelDef } from "./registry";

/** Contenu d'un panneau derrière son filet d'erreur : un panneau qui plante n'emporte pas l'app. */
export function PanelContent({ panel }: { panel: PanelDef }) {
  const Content = panel.component;
  return (
    <ErrorBoundary scope={panel.id}>
      <Content />
    </ErrorBoundary>
  );
}
