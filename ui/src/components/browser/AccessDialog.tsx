import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  accessDraftStore,
  saveDraft,
  TAG_COLORS,
  type TagColor,
  tagColor,
} from "../../browser/store";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { CheckIcon } from "../ui/icons";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";

/**
 * Nommer un accès rapide et lui donner une couleur (ajout depuis le dialog natif ou un dossier
 * glissé depuis l'OS, ou « Renommer »). Nom et couleur sont proposés d'après le dossier.
 */
export function AccessDialog() {
  const { t } = useTranslation();
  const draft = useStore(accessDraftStore);
  const [name, setName] = useState("");
  const [color, setColor] = useState<TagColor>("gray");
  useEffect(() => {
    if (!draft) return;
    setName(draft.name);
    setColor(draft.color);
  }, [draft]);

  const close = () => accessDraftStore.set(null);
  const submit = () => {
    if (!draft || !name.trim()) return;
    void saveDraft({ ...draft, name: name.trim(), color });
    close();
  };
  const editing = !!draft?.id;

  return (
    <Dialog
      open={!!draft}
      onClose={close}
      title={editing ? t("browser.dialog.editTitle") : t("browser.dialog.addTitle")}
      description={draft?.path}
      width="sm"
      placement="top"
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" onClick={submit} disabled={!name.trim()}>
            {editing ? t("dialogs.save") : t("browser.dialog.add")}
          </Button>
        </>
      }
    >
      <label className="flex flex-col gap-1 text-sm text-fg-muted">
        {t("browser.dialog.name")}
        <input
          autoFocus
          value={name}
          maxLength={80}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          className="h-7 field px-2 text-fg outline-none"
        />
      </label>
      <fieldset className="flex flex-col gap-1.5">
        <legend className="mb-1.5 text-sm text-fg-muted">{t("browser.dialog.color")}</legend>
        <div role="radiogroup" onKeyDown={radioKeyDown} className="flex flex-wrap gap-1.5">
          {TAG_COLORS.map((c, index) => {
            const selected = c === color;
            return (
              // biome-ignore lint/a11y/useSemanticElements: pastille de couleur, rôle radio explicite
              <button
                key={c}
                type="button"
                role="radio"
                aria-checked={selected}
                tabIndex={radioTabIndex(selected, TAG_COLORS.includes(color), index === 0)}
                aria-label={tk(`browser.colors.${c}`)}
                title={tk(`browser.colors.${c}`)}
                onClick={() => setColor(c)}
                className={`press flex size-7 items-center justify-center rounded-full outline-offset-2 transition-transform duration-(--dur-fast) ease-(--ease-out) ${selected ? "scale-110" : "hover:scale-105"}`}
                style={{ backgroundColor: tagColor(c) }}
              >
                {selected && <CheckIcon size={14} className="text-bg" aria-hidden />}
              </button>
            );
          })}
        </div>
      </fieldset>
    </Dialog>
  );
}
