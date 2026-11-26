import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

/** Petit dialog « nommer » (layout enregistré…). Style DA : rayon 10 px, ombre, titre 15 px. */
export function NameDialog({
  open,
  title,
  label,
  onClose,
  onSubmit,
  initial = "",
  warning,
}: {
  open: boolean;
  /** Avertissement pour un nom donné (nom déjà pris…), affiché sous le champ. */
  warning?: (name: string) => string | null;
  /** Valeur de départ (renommer). */
  initial?: string;
  title: string;
  label: string;
  onClose: () => void;
  onSubmit: (name: string) => void;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState(initial);
  // Rouvert pour un autre objet : on repart de sa valeur.
  useEffect(() => {
    if (open) setName(initial);
  }, [open, initial]);
  const notice = warning?.(name.trim()) ?? null;
  const submit = () => {
    if (!name.trim()) return;
    onSubmit(name.trim());
    setName("");
    onClose();
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      width="sm"
      placement="top"
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" onClick={submit} disabled={!name.trim()}>
            {t("dialogs.save")}
          </Button>
        </>
      }
    >
      <label className="flex flex-col gap-1 text-sm text-fg-muted">
        {label}
        <input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          className="h-7 field px-2 text-fg outline-none"
        />
      </label>
      {notice && (
        <p role="status" className="text-2xs text-warning">
          {notice}
        </p>
      )}
    </Dialog>
  );
}
