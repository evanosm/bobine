import { useTranslation } from "react-i18next";
import { createStore, useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { onboardingStore } from "./onboarding";
import { TIP_IDS, tipText } from "./tips";

export const tipsDialogOpen = createStore(false);

/**
 * « Astuces » du menu Aide (audit P2-3) : toutes les astuces, vues ou non, relisibles à tout
 * moment. Un toast manqué ne revenait jamais.
 */
export function TipsDialog() {
  const { t } = useTranslation();
  const open = useStore(tipsDialogOpen);
  const seen = useStore(onboardingStore).tips;
  const close = () => tipsDialogOpen.set(false);
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("tips.dialogTitle")}
      description={t("tips.dialogHint")}
      actions={
        <Button variant="primary" onClick={close}>
          {t("dialogs.close")}
        </Button>
      }
    >
      <ul className="flex flex-col gap-2.5">
        {TIP_IDS.map((id) => (
          <li key={id} className="text-sm text-fg">
            {tipText(id)}
            {!seen.includes(id) && (
              <span className="ml-1.5 text-2xs text-accent">{t("tips.new")}</span>
            )}
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
