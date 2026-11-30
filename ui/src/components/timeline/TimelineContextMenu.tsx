import * as ContextMenu from "@radix-ui/react-context-menu";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { actionLabel, actionsVersion, getAction, isEnabled } from "../../actions/registry";
import { bindingsStore, formatCombo } from "../../actions/shortcuts";
import type { Clip, ContextRef, FadeCurve, Sequence } from "../../bindings";
import { extensionsStore } from "../../extensions/extensions";
import { pluginMenuGroups } from "../../extensions/panels";

import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { fadeCurvesFor, fadeSeconds } from "../../project/clipTiming";
import * as editing from "../../project/editing";
import { LAYOUTS } from "../../project/layouts";
import { removeTransition, setFade } from "../../project/retouch";
import { canDecomposeSelection } from "../../project/svgLayers";
import { askAgentAbout } from "../ai/askAbout";
import { canReframe } from "../ai/reframe";
import { canTrackRegion } from "../ai/trackRegion";
import { PluginGlyph } from "../plugins/PluginGlyph";
import { ChevronRightIcon, PluginIcon, TrashIcon } from "../ui/icons";
import type { MenuTarget } from "./timelineModel";

/**
 * Clic droit sur la zone des clips : poignée de fondu ou transition visée (V4), « Scinder ici »,
 * puis les entrées du registre d'actions (audit timeline-11) et « Demander à l'agent » (V2).
 */
export function TimelineMenuContent({
  menuTarget,
  splitAt,
  contextRef,
  sequence,
  findClip,
}: {
  menuTarget: MenuTarget;
  splitAt: { clip: string; seconds: number } | null;
  contextRef: ContextRef | null;
  sequence: Sequence | null;
  findClip: (id: string) => Clip | null;
}) {
  const { t } = useTranslation();
  return (
    <ContextMenu.Portal>
      <ContextMenu.Content className={MENU_PANEL}>
        {menuTarget?.type === "fade" && (
          <>
            <ContextMenu.Label className="px-2 pt-1.5 pb-1 text-2xs text-fg-muted">
              {menuTarget.edge === "in" ? t("fades.shapeIn") : t("fades.shapeOut")}
            </ContextMenu.Label>
            {fadeCurvesFor(menuTarget.kind).map((curve: FadeCurve) => (
              <ContextItem
                key={curve}
                onSelect={() => {
                  const clip = findClip(menuTarget.clip);
                  if (!clip) return;
                  const seconds =
                    fadeSeconds(clip)[menuTarget.edge === "in" ? "fadeIn" : "fadeOut"];
                  void setFade([clip.id], menuTarget.edge, seconds || 0.5, curve);
                }}
              >
                {tk(`fades.curves.${curve}`)}
              </ContextItem>
            ))}
            <ContextItem onSelect={() => void setFade([menuTarget.clip], menuTarget.edge, 0)}>
              {t("fades.remove")}
            </ContextItem>
            <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
          </>
        )}
        {menuTarget?.type === "transition" && (
          <>
            <ContextItem danger onSelect={() => removeTransition(menuTarget.id)}>
              {t("transitions.remove")}
            </ContextItem>
            <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
          </>
        )}
        {splitAt && (
          <ContextItem onSelect={() => editing.splitClipAt(splitAt.clip, splitAt.seconds)}>
            {t("timeline.splitHere")}
          </ContextItem>
        )}
        {/* Entrées du registre (audit timeline-11) : libellé, raccourci et état communs
        avec le clavier, la palette et la barre contextuelle. */}
        <ContextActionItem
          id="timeline.cut"
          disabled={!sequence || editing.clipsToCut(sequence).length === 0}
        />
        <ContextActionItem id="edit.copy" />
        <ContextActionItem id="edit.cut" />
        <ContextActionItem id="edit.paste" />
        <ContextActionItem id="timeline.toggleEnabled" />
        <ContextActionItem id="timeline.toggleLink" />
        {/* 0.6-D : seulement sur un SVG entier à plusieurs calques. */}
        {canDecomposeSelection() && <ContextActionItem id="timeline.decomposeSvg" />}
        <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
        <LayoutItems />
        <PluginItems onClip={splitAt !== null} />
        <ContextActionItem id="ai.removeSilences" />
        {canReframe() && <ContextActionItem id="ai.reframe" />}
        {canTrackRegion() && <ContextActionItem id="ai.trackRegion" />}
        <ContextItem
          disabled={!contextRef}
          onSelect={() => contextRef && askAgentAbout(contextRef)}
        >
          {t("agentContext.askAgent")}
        </ContextItem>
        <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
        <ContextActionItem id="edit.delete" danger />
        <ContextActionItem id="edit.rippleDelete" danger />
      </ContextMenu.Content>
    </ContextMenu.Portal>
  );
}

function ContextItem({
  children,
  onSelect,
  disabled,
  danger,
  shortcut,
}: {
  children: ReactNode;
  onSelect: () => void;
  disabled?: boolean;
  danger?: boolean;
  shortcut?: string | undefined;
}) {
  return (
    <ContextMenu.Item
      disabled={disabled}
      onSelect={onSelect}
      className={`flex h-7 items-center gap-2 rounded-md px-2 outline-none data-[disabled]:text-fg-subtle data-[highlighted]:bg-pressed ${
        danger ? "text-danger" : ""
      }`}
    >
      {/* Action destructive : toujours une icône en plus de la couleur (knowledge/11). */}
      <span className="flex w-4 justify-center">
        {danger && <TrashIcon size={14} aria-hidden />}
      </span>
      <span className="flex-1 truncate">{children}</span>
      {shortcut && <kbd className="kbd ml-4 bg-transparent">{shortcut}</kbd>}
    </ContextMenu.Item>
  );
}

const MENU_PANEL =
  "float-in z-50 min-w-52 rounded-lg glass p-1 text-sm shadow-[var(--shadow-float)]";
const SUB_TRIGGER =
  "flex h-7 items-center gap-2 rounded-md px-2 outline-none data-[highlighted]:bg-pressed data-[state=open]:bg-pressed";

/** « Mise en page » : les mises en page de Bob sur les clips image choisis (2 ou 3 selon la forme). */
function LayoutItems() {
  const { t } = useTranslation();
  return (
    <ContextMenu.Sub>
      <ContextMenu.SubTrigger className={SUB_TRIGGER}>
        <span className="flex-1 truncate pl-6">{t("timeline.layoutMenu")}</span>
        <ChevronRightIcon size={14} aria-hidden className="text-fg-subtle" />
      </ContextMenu.SubTrigger>
      <ContextMenu.Portal>
        <ContextMenu.SubContent className={MENU_PANEL}>
          {LAYOUTS.map(({ id }) => (
            <ContextActionItem key={id} id={`timeline.layout.${id}`} />
          ))}
        </ContextMenu.SubContent>
      </ContextMenu.Portal>
    </ContextMenu.Sub>
  );
}

/**
 * Commandes de plugin déclarées pour ce clic droit (`contributes.menus`) : `timeline` partout,
 * `clip` en plus quand on a cliqué sur un clip. Rangées sous « Plugins », un sous-menu par plugin
 * avec son icône. Rien (ni séparateur) sans plugin concerné.
 */
function PluginItems({ onClip }: { onClip: boolean }) {
  const { t } = useTranslation();
  const list = useStore(extensionsStore);
  useStore(actionsVersion);
  const groups = pluginMenuGroups(list, onClip ? ["clip", "timeline"] : ["timeline"]);
  if (groups.length === 0) return null;
  return (
    <>
      <ContextMenu.Sub>
        <ContextMenu.SubTrigger className={SUB_TRIGGER}>
          <PluginIcon size={14} aria-hidden className="text-fg-muted" />
          <span className="flex-1 truncate">{t("timeline.pluginsMenu")}</span>
          <ChevronRightIcon size={14} aria-hidden className="text-fg-subtle" />
        </ContextMenu.SubTrigger>
        <ContextMenu.Portal>
          <ContextMenu.SubContent className={MENU_PANEL}>
            {groups.map((group) => (
              <ContextMenu.Sub key={group.extension}>
                <ContextMenu.SubTrigger className={SUB_TRIGGER}>
                  <PluginGlyph extension={group.extension} icon={group.icon} size={14} />
                  <span className="flex-1 truncate">{group.name}</span>
                  <ChevronRightIcon size={14} aria-hidden className="text-fg-subtle" />
                </ContextMenu.SubTrigger>
                <ContextMenu.Portal>
                  <ContextMenu.SubContent className={MENU_PANEL}>
                    {group.actions.map((id) => (
                      <ContextActionItem key={id} id={id} />
                    ))}
                  </ContextMenu.SubContent>
                </ContextMenu.Portal>
              </ContextMenu.Sub>
            ))}
          </ContextMenu.SubContent>
        </ContextMenu.Portal>
      </ContextMenu.Sub>
      <ContextMenu.Separator className="my-1 h-px bg-border-strong" />
    </>
  );
}

/** Entrée du clic droit tirée du registre d'actions, avec son raccourci (comme `ActionItem`). */
function ContextActionItem({
  id,
  danger,
  disabled,
}: {
  id: string;
  danger?: boolean;
  /** Condition en plus de celle de l'action (point cliqué, tête de lecture). */
  disabled?: boolean;
}) {
  const bindings = useStore(bindingsStore);
  const action = getAction(id);
  if (!action) return null;
  const combo = bindings[id]?.[0];
  return (
    <ContextItem
      danger={danger ?? false}
      disabled={disabled || !isEnabled(action)}
      shortcut={combo ? formatCombo(combo) : undefined}
      onSelect={() => action.run()}
    >
      {actionLabel(action)}
    </ContextItem>
  );
}
