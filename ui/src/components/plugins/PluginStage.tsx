import { AnimatePresence, m } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { formatCombo, isTextEntry } from "../../actions/shortcuts";
import { extensionsStore, localizedName } from "../../extensions/extensions";
import { closeStage, escapeClosesStage, stagePanel, stageStore } from "../../extensions/stage";
import { useSlideMotion } from "../../layout/panelMotion";
import { layoutStore } from "../../layout/store";
import { useStore } from "../../lib/store";
import { CloseIcon } from "../ui/icons";
import { PluginGlyph } from "./PluginGlyph";
import { PluginPanelView } from "./PluginPanelView";

/**
 * Panneau de plugin sur la scène (0.6.5) : posé PAR-DESSUS la zone de l'image (viewer, mini-barre,
 * poignées), bord à bord, tant qu'il est ouvert ; le viewer reste monté dessous (son image wgpu
 * est cachée par le fond opaque), la timeline et l'Inspector restent à leur place. En-tête de
 * Bobine (plugin, panneau, « Revenir au montage »), page du plugin dans la même iframe isolée
 * que ses autres panneaux.
 */
export function PluginStage() {
  const { t } = useTranslation();
  const list = useStore(extensionsStore);
  const panel = stagePanel(list, useStore(stageStore));
  const view = panel ? list.find((v) => v.extension.id === panel.extension) : undefined;
  const plugin = view ? localizedName(view.extension.name) : "";
  const motion = useSlideMotion({ scale: 0.985 });
  const open = panel !== null;

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      const close = escapeClosesStage({
        key: e.key,
        defaultPrevented: e.defaultPrevented,
        textEntry: isTextEntry(e.target),
        overlayOpen: document.querySelector("[role=menu], [role=dialog]") !== null,
        libraryOpen: layoutStore.get().library.open,
      });
      if (!close) return;
      // Échap a servi à revenir au montage : pas aussi `edit.deselect`.
      e.preventDefault();
      closeStage();
    };
    // En capture : passe avant les raccourcis globaux, qui ignorent un Échap `defaultPrevented`.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);

  return (
    <AnimatePresence initial={false}>
      {panel && (
        <m.section
          key={panel.tab}
          data-plugin-stage={panel.tab}
          aria-label={t("extensions.stage.label", { plugin })}
          {...motion}
          // `.panel-card` (hors @layer) impose `position: relative` : la carte est un enfant.
          className="absolute inset-0 z-20 flex"
        >
          <div className="panel-card flex min-h-0 min-w-0 flex-1 flex-col bg-surface">
            <header className="flex h-11 shrink-0 items-center gap-2 border-b border-border pr-2 pl-panel">
              <PluginGlyph extension={panel.extension} icon={panel.icon} size={16} />
              <span className="truncate text-sm font-medium text-fg-muted">{plugin}</span>
              {panel.title !== plugin && (
                <h2 className="min-w-0 truncate text-sm font-semibold text-fg">{panel.title}</h2>
              )}
              <span className="flex-1" />
              <button
                type="button"
                onClick={() => closeStage()}
                className="press inline-flex h-8 shrink-0 items-center gap-2 rounded-full bg-surface-raised pr-1.5 pl-3 text-sm font-medium text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover"
              >
                <CloseIcon size={12} aria-hidden />
                {t("extensions.stage.back")}
                <kbd className="kbd">{formatCombo("escape")}</kbd>
              </button>
            </header>
            <div className="relative flex min-h-0 flex-1 flex-col">
              <PluginPanelView panel={panel} />
            </div>
          </div>
        </m.section>
      )}
    </AnimatePresence>
  );
}
