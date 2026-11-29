import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import i18n, { LANGUAGES, type Language, setLanguage } from "../../i18n";
import { useStore } from "../../lib/store";
import { celebrationEnabled, setCelebrationEnabled } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import {
  checkForUpdates,
  toggleAutoCheck,
  toggleBetaChannel,
  updateSettingsStore,
} from "../updates/updates";
import { Applied, useApplied } from "./Applied";
import { ThemePicker } from "./ThemePicker";

/**
 * Réglages qui ne passent pas par `prefs.ts` (la langue, le thème et les mises à jour ont déjà
 * leur stockage) mais suivent la même présentation, chaque changement confirmé. Langue et mises
 * à jour vont dans Général, thème et animation de fin d'export dans Apparence.
 */

/** Libellés de recherche de ces lignes et leur rubrique, pour que la recherche de la fenêtre les trouve. */
export const EXTRA_KEYS = {
  "settings.general.language": "general",
  "settings.general.updates": "general",
  "settings.general.theme": "appearance",
  "settings.theme.palette": "appearance",
  "settings.general.exportAnimation": "appearance",
} as const;
export type ExtraKey = keyof typeof EXTRA_KEYS;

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
  const row = (
    <div className="flex min-h-8 items-center gap-3">
      <span className="min-w-0 flex-1 text-sm text-fg">{label}</span>
      {children}
      <Applied shown={applied} />
    </div>
  );
  // Aide au survol, jamais sous le contrôle (0.4.3).
  return (
    <div className="py-1">
      {hint ? (
        <Tooltip label={hint} side="top">
          {row}
        </Tooltip>
      ) : (
        row
      )}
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

export function LanguageLine() {
  const { t } = useTranslation();
  const [applied, flash] = useApplied();
  return (
    <Line label={t("settings.general.language")} applied={applied}>
      <Segmented
        label={t("settings.general.language")}
        value={i18n.language as Language}
        options={LANGUAGES.map((lang) => ({ value: lang, label: t(`languages.${lang}`) }))}
        onChange={(lang) => {
          setLanguage(lang);
          flash();
        }}
      />
    </Line>
  );
}

export function UpdateLines() {
  const { t } = useTranslation();
  const update = useStore(updateSettingsStore);
  return (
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
  );
}

export function ExportAnimationLine() {
  const { t } = useTranslation();
  const celebration = useStore(celebrationEnabled);
  return (
    <SwitchLine
      label={t("settings.general.exportAnimation")}
      hint={t("settings.general.exportAnimationHint")}
      on={celebration}
      onChange={() => setCelebrationEnabled(!celebration)}
    />
  );
}

/** Lignes trouvées par la recherche, dans l'ordre de la fenêtre. */
export function ExtraResults({ keys }: { keys: readonly ExtraKey[] }) {
  const has = (key: ExtraKey) => keys.includes(key);
  return (
    <div>
      {has("settings.general.language") && <LanguageLine />}
      {has("settings.general.updates") && <UpdateLines />}
      {(has("settings.general.theme") || has("settings.theme.palette")) && <ThemePicker />}
      {has("settings.general.exportAnimation") && <ExportAnimationLine />}
    </div>
  );
}
