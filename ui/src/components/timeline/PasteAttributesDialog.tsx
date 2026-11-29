import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import {
  ATTRIBUTE_PARTS,
  type AttributeChoice,
  attributeSource,
  attributeTargets,
  availableParts,
  pasteAttributesCommands,
} from "../../project/pasteAttributes";
import { activeSequence, projectStore } from "../../project/useProject";
import { clipboardStore, selectionStore } from "../../state/selection";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Toggle } from "../ui/Toggle";
import { clipName } from "./TimelineAnnouncer";

/** Dialog ouvert. Les cibles se relisent à la validation (la sélection peut avoir changé). */
const openStore = createStore(false);
/** Dernier choix, gardé pour la session (on recolle souvent la même chose sur 20 plans). */
const choiceStore = createStore<AttributeChoice>({
  effects: true,
  transform: true,
  speed: true,
  masks: true,
});

function context() {
  const seq = activeSequence(projectStore.get().project);
  if (!seq) return null;
  const source = attributeSource(clipboardStore.get(), seq);
  if (!source) return null;
  return { source, targets: attributeTargets(seq, selectionStore.get().clips, source) };
}

/** Action « Coller les attributs… » : explique ce qui manque, sinon ouvre le choix. */
export function openPasteAttributes(): void {
  const found = context();
  if (!found) {
    notify("info", tk("pasteAttributes.noSource"));
    return;
  }
  if (found.targets.length === 0) {
    notify("info", tk("pasteAttributes.noTarget"));
    return;
  }
  openStore.set(true);
}

/**
 * Coller les attributs (0.6.4, UX-3, le Alt+V de Resolve) : un interrupteur par part que la
 * source peut donner (effets et masques comptés), Coller applique en une étape d'annulation.
 */
export function PasteAttributesDialog() {
  const { t } = useTranslation();
  const open = useStore(openStore);
  const choice = useStore(choiceStore);
  useStore(projectStore);
  useStore(selectionStore);
  const found = open ? context() : null;
  const close = () => openStore.set(false);
  if (!found) return null;

  const { source, targets } = found;
  const can = availableParts(source);
  const commands = pasteAttributesCommands(source, targets, choice);
  const counts = {
    effects: (source.props.effects ?? []).length,
    masks: (source.props.masks ?? []).length,
  };
  const label = (part: (typeof ATTRIBUTE_PARTS)[number]) =>
    part === "effects" || part === "masks"
      ? tk(`pasteAttributes.parts.${part}`, { count: counts[part] })
      : tk(`pasteAttributes.parts.${part}`);
  const apply = () => {
    if (!commands) return;
    void run("pasteAttributes.history", commands, { count: targets.length });
    close();
  };

  return (
    <Dialog
      open={open}
      onClose={close}
      width="sm"
      title={t("pasteAttributes.title")}
      description={t("pasteAttributes.from", {
        clip: clipName(projectStore.get().project, source),
        count: targets.length,
      })}
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" disabled={!commands} onClick={apply}>
            {t("pasteAttributes.apply")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col">
        {ATTRIBUTE_PARTS.filter((part) => can[part]).map((part) => (
          <Toggle
            key={part}
            label={label(part)}
            checked={choice[part]}
            onChange={(on) => choiceStore.set({ ...choiceStore.get(), [part]: on })}
          />
        ))}
      </div>
    </Dialog>
  );
}
