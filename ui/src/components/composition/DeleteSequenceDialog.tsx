import { useTranslation } from "react-i18next";
import { createStore, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { useProject } from "../../project/useProject";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";

/** Composition dont on demande la suppression (id), `null` = dialog fermé. */
export const deleteSequenceStore = createStore<string | null>(null);

/**
 * Confirmation avant `DeleteSequence` : le nom et le nombre de clips perdus, Échap ou « Annuler »
 * la garde. La dernière composition ne se supprime pas (Rust refuse `last_sequence`) : les
 * entrées qui ouvrent ce dialog sont alors désactivées.
 */
export function DeleteSequenceDialog() {
  const { t } = useTranslation();
  const project = useProject();
  const id = useStore(deleteSequenceStore);
  const target = project?.sequences.find((s) => s.id === id) ?? null;
  const close = () => deleteSequenceStore.set(null);
  const clips = target?.tracks.reduce((sum, track) => sum + track.clips.length, 0) ?? 0;
  return (
    <Dialog
      open={target != null}
      onClose={close}
      width="sm"
      title={t("composition.deleteTitle", { name: target?.name ?? "" })}
      description={
        clips > 0 ? t("composition.deleteClips", { count: clips }) : t("composition.deleteEmpty")
      }
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("composition.deleteCancel")}
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              if (target)
                void run(
                  "history.deleteComposition",
                  [{ type: "DeleteSequence", sequence: target.id }],
                  {
                    name: target.name,
                  },
                );
              close();
            }}
          >
            {t("composition.deleteConfirm")}
          </Button>
        </>
      }
    />
  );
}
