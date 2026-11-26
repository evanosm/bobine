import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import i18n, { LANGUAGES, type Language, setLanguage } from "../../i18n";
import { useStore } from "../../lib/store";
import { setTheme, THEMES, themeStore } from "../../styles/theme";
import { celebrationEnabled, setCelebrationEnabled } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";
import {
  checkForUpdates,
  toggleAutoCheck,
  toggleBetaChannel,
  updateSettingsStore,
} from "../updates/updates";
import { Applied, useApplied } from "./Applied";

/**
 * Réglages d'interface qui vivaient dans les menus (langue, thème, mises à jour, animation de fin
 * d'export) : rangés en tête de la rubrique Général (R-1). Ils ne passent pas par `prefs.ts`
 * (la langue, le thème et les mises à jour ont déjà leur stockage), mais suivent la même
 * présentation, et chaque changement est confirmé.
 */

/** Libellés de recherche des lignes ci-dessous, pour que la recherche de la fenêtre les trouve. */
export const GENERAL_EXTRA_KEYS = [
  "settings.general.language",
  "settings.general.theme",
  "settings.general.updates",
  "settings.general.exportAnimation",
] as const;

function Line({
  label,
  hint,
  children,
  applied,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
  applied: boolean;
}) {
  return (
    <div className="flex flex-col gap-0.5 py-1">
      <div className="flex min-h-8 items-center gap-3">
        <span className="min-w-0 flex-1 text-sm text-fg">{label}</span>
        {children}
        <Applied shown={applied} />
      </div>
      {hint && <p className="max-w-[46ch] text-2xs text-fg-subtle">{hint}</p>}
    </div>
  );
}

function SwitchLine({
  label,
  hint,
  on,
  onChange,
}: {
  label: string;
  hint?: string;
  on: boolean;
  onChange: () => void;
}) {
  const [applied, flash] = useApplied();
  return (
    <Line label={label} applied={applied} {...(hint ? { hint } : {})}>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-label={label}
        onClick={() => {
          onChange();
          flash();
        }}
        className="no-press flex h-8 items-center"
      >
        <Switch on={on} />
      </button>
    </Line>
  );
}

export function GeneralExtras({ show }: { show: (key: string) => boolean }) {
  const { t } = useTranslation();
  const theme = useStore(themeStore);
  const update = useStore(updateSettingsStore);
  const celebration = useStore(celebrationEnabled);
  const [langApplied, flashLang] = useApplied();
  const [themeApplied, flashTheme] = useApplied();
  const themeLabel = { dark: "themeDark", light: "themeLight", system: "themeSystem" } as const;
  return (
    <div>
      {show("settings.general.language") && (
        <Line label={t("settings.general.language")} applied={langApplied}>
          <Segmented
            label={t("settings.general.language")}
            value={i18n.language as Language}
            options={LANGUAGES.map((lang) => ({ value: lang, label: t(`languages.${lang}`) }))}
            onChange={(lang) => {
              setLanguage(lang);
              flashLang();
            }}
          />
        </Line>
      )}
      {show("settings.general.theme") && (
        <Line label={t("settings.general.theme")} applied={themeApplied}>
          <Segmented
            label={t("settings.general.theme")}
            value={theme}
            options={THEMES.map((option) => ({
              value: option,
              label: t(`actions.file.${themeLabel[option]}`),
            }))}
            onChange={(next) => {
              setTheme(next);
              flashTheme();
            }}
          />
        </Line>
      )}
      {show("settings.general.exportAnimation") && (
        <SwitchLine
          label={t("settings.general.exportAnimation")}
          hint={t("settings.general.exportAnimationHint")}
          on={celebration}
          onChange={() => setCelebrationEnabled(!celebration)}
        />
      )}
      {show("settings.general.updates") && (
        <>
          <SwitchLine
            label={t("actions.file.autoUpdates")}
            on={update.auto_check}
            onChange={() => void toggleAutoCheck()}
          />
          <SwitchLine
            label={t("actions.file.betaUpdates")}
            on={update.channel === "beta"}
            onChange={() => void toggleBetaChannel()}
          />
          <div className="py-1">
            <Button onClick={checkForUpdates}>{t("actions.file.checkUpdates")}</Button>
          </div>
        </>
      )}
    </div>
  );
}
