import { useState } from "react";
import { useTranslation } from "react-i18next";
import { newId } from "../../lib/store";
import { run } from "../../project/dispatch";
import { useProject } from "../../project/useProject";
import { ActionItem } from "../ui/ActionItem";
import { IconButton } from "../ui/Button";
import { ContextItem, ContextMenu, ContextSeparator } from "../ui/ContextMenu";
import { PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuTrigger } from "../ui/Menu";
import { NameDialog } from "../ui/NameDialog";
import { deleteSequenceStore } from "./DeleteSequenceDialog";

/**
 * Onglets de compositions au-dessus de la timeline (V1) : une séquence par onglet. Clic :
 * l'afficher ; double-clic : la renommer ; clic droit : renommer, dupliquer, supprimer (avec
 * confirmation) ; « + » : nouvelle, dupliquer, supprimer l'active.
 * Changer d'onglet passe par `SetActiveSequence` (les commandes visent la séquence active :
 * le journal doit pouvoir rejouer ce changement).
 */
export function SequenceTabs() {
  const { t } = useTranslation();
  const project = useProject();
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  if (!project) return null;
  const single = project.sequences.length <= 1;
  return (
    <div
      role="tablist"
      aria-label={t("composition.tabs")}
      className="flex h-9 shrink-0 items-center gap-0.5 border-b border-border px-1.5"
    >
      {project.sequences.map((sequence) => {
        const active = sequence.id === project.active_sequence;
        return (
          <ContextMenu
            key={sequence.id}
            trigger={
              <button
                type="button"
                role="tab"
                aria-selected={active}
                title={t("composition.tabHint")}
                onClick={() => {
                  if (active) return;
                  void run(
                    "history.switchComposition",
                    [{ type: "SetActiveSequence", sequence: sequence.id }],
                    { name: sequence.name },
                  );
                }}
                onDoubleClick={() => setRenaming({ id: sequence.id, name: sequence.name })}
                className={`h-7 max-w-48 truncate rounded-md px-3 text-sm font-medium transition-colors duration-(--dur-fast) ease-(--ease-out) ${
                  active
                    ? "bg-pressed text-fg shadow-[var(--shadow-control)]"
                    : "text-fg-muted hover:bg-hover hover:text-fg"
                }`}
              >
                {sequence.name}
              </button>
            }
          >
            <ContextItem onSelect={() => setRenaming({ id: sequence.id, name: sequence.name })}>
              {t("composition.rename")}
            </ContextItem>
            <ContextItem
              onSelect={() =>
                void run("history.duplicateComposition", [
                  {
                    type: "DuplicateSequence",
                    sequence: sequence.id,
                    new_id: newId(),
                    name: t("composition.copyName", { name: sequence.name }),
                  },
                ])
              }
            >
              {t("actions.composition.duplicate")}
            </ContextItem>
            <ContextSeparator />
            <ContextItem
              danger
              disabled={single}
              onSelect={() => deleteSequenceStore.set(sequence.id)}
            >
              {t("actions.composition.delete")}
            </ContextItem>
          </ContextMenu>
        );
      })}
      <Menu>
        <MenuTrigger asChild>
          <IconButton icon={PlusIcon} size="sm" label={t("composition.add")} />
        </MenuTrigger>
        <MenuContent>
          <ActionItem id="composition.new" />
          <ActionItem id="composition.duplicate" />
          <ActionItem id="composition.vertical" />
          <ActionItem id="composition.settings" />
          <ActionItem id="composition.delete" />
        </MenuContent>
      </Menu>
      <NameDialog
        open={renaming != null}
        initial={renaming?.name ?? ""}
        title={t("composition.rename")}
        label={t("composition.name")}
        onClose={() => setRenaming(null)}
        onSubmit={(name) => {
          if (renaming)
            void run("history.renameComposition", [
              { type: "RenameSequence", sequence: renaming.id, name },
            ]);
        }}
      />
    </div>
  );
}
