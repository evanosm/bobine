import { useEffect, useRef } from "react";
import type { PluginPanel } from "../../extensions/panels";
import { attachPanel, extensionUrl, isolatedFrame } from "../../extensions/pluginHost";

/**
 * Panneau d'un plugin dans la bibliothèque (lot P2) : sa page d'interface dans une iframe isolée
 * (origine opaque, CSP du plugin), qui parle au pont comme sa logique. Le panneau reçoit son id
 * dans l'ancre de l'URL (`#panel=<id>`) : une même page peut servir plusieurs panneaux.
 */
export function PluginPanelView({ panel }: { panel: PluginPanel }) {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const frame = isolatedFrame(
      `${extensionUrl(panel.extension, panel.ui)}#panel=${encodeURIComponent(panel.panel)}`,
    );
    frame.title = panel.title;
    frame.className = "h-full w-full border-0 bg-transparent";
    const detach = attachPanel(panel.extension, frame);
    element.append(frame);
    return () => {
      detach();
      frame.remove();
    };
  }, [panel.extension, panel.panel, panel.ui, panel.title]);

  return <div ref={host} className="flex min-h-0 flex-1 flex-col" />;
}
