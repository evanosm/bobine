import { m, useReducedMotion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { actionLabel, allActions, getAction, isHidden } from "../../actions/registry";
import {
  activePreset,
  captureCombo,
  conflictsFor,
  exportShortcuts,
  parseShortcuts,
  withActionCombos,
  withComboFreed,
  withoutOverride,
} from "../../actions/shortcutEditor";
import { PRESET_IDS, PRESETS, type PresetId } from "../../actions/shortcutPresets";
import {
  bindingsStore,
  formatCombo,
  overridesStore,
  setUserOverrides,
} from "../../actions/shortcuts";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { DUR, EASE_OUT } from "../../styles/motion";
import { CATEGORIES, categoryOf, normalize } from "../palette/categories";
import { Button } from "../ui/Button";
import { ResetIcon } from "../ui/icons";
import { SearchField } from "../ui/SearchField";
import { Segmented } from "../ui/Segmented";
import { Applied, useApplied } from "./Applied";

type Pending = { combo: string; conflicts: string[] };

/**
 * Réglages > Raccourcis (R-5) : toutes les actions du registre avec leur raccourci, cherchables,
 * réaffectables par capture de touche. Un conflit est montré AVANT d'écraser (qui l'utilise,
 * « Réaffecter » ou « Annuler »). Les surcharges vont dans `shortcuts.json` (`setUserOverrides`) ;
 * le moteur de raccourcis et le menu natif relisent `bindingsStore` tout de suite.
 */
export function ShortcutsSettings() {
  const { t } = useTranslation();
  const bindings = useStore(bindingsStore);
  const overrides = useStore(overridesStore);
  const [query, setQuery] = useState("");
  const [capturing, setCapturing] = useState<string | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const [applied, flash] = useApplied();
  const fileInput = useRef<HTMLInputElement>(null);
  const preset = activePreset(overrides);

  const groups = useMemo(() => {
    const q = normalize(query).trim();
    const entries = allActions()
      .filter((action) => !isHidden(action.id))
      .map((action) => ({
        id: action.id,
        label: actionLabel(action),
        category: categoryOf(action),
      }))
      .filter((entry) => !q || normalize(`${entry.label} ${entry.id}`).includes(q));
    return CATEGORIES.map((category) => ({
      category,
      entries: entries.filter((entry) => entry.category === category),
    })).filter((group) => group.entries.length > 0);
  }, [query]);

  const stopCapture = () => {
    setCapturing(null);
    setPending(null);
  };

  const assign = (id: string, combo: string, free: boolean) => {
    let next = overrides;
    if (free) next = withComboFreed(next, bindings, id, combo);
    next = withActionCombos(next, id, [combo]);
    setUserOverrides(next);
    stopCapture();
    flash();
  };

  // Pendant la capture, TOUTES les touches vont ici (le moteur de raccourcis ne doit rien lancer).
  useEffect(() => {
    if (!capturing || pending) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return stopCapture();
      const combo = captureCombo(e);
      if (!combo) return;
      const conflicts = conflictsFor(bindings, capturing, combo);
      if (conflicts.length === 0) assign(capturing, combo, false);
      else setPending({ combo, conflicts });
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
    // biome-ignore lint/correctness/useExhaustiveDependencies: `assign` relit `overrides` et `bindings` à chaque capture
  }, [capturing, pending, bindings, stopCapture, assign]);

  const applyPreset = (id: PresetId) => {
    setUserOverrides({ ...PRESETS[id] });
    stopCapture();
    flash();
  };

  const copyExport = () => {
    void navigator.clipboard.writeText(exportShortcuts(overrides)).then(
      () => notify("ok", t("settings.shortcuts.exported")),
      () => notify("error", t("settings.shortcuts.exportFailed")),
    );
  };

  const importFile = async (file: File | undefined) => {
    if (!file) return;
    const parsed = parseShortcuts(await file.text());
    if (!parsed) {
      notify("error", t("settings.shortcuts.importFailed"));
      return;
    }
    setUserOverrides(parsed);
    flash();
    notify("ok", t("settings.shortcuts.imported", { count: Object.keys(parsed).length }));
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Segmented
          label={t("settings.shortcuts.preset")}
          value={preset ?? ("custom" as PresetId)}
          options={[
            ...PRESET_IDS.map((id) => ({
              value: id,
              label: t(`settings.shortcuts.presets.${id}`),
            })),
            ...(preset === null
              ? [
                  {
                    value: "custom" as PresetId,
                    label: t("settings.shortcuts.presets.custom"),
                    disabled: true,
                  },
                ]
              : []),
          ]}
          onChange={applyPreset}
        />
        <Applied shown={applied} />
        <span className="flex-1" />
        <Button variant="ghost" onClick={copyExport}>
          {t("settings.shortcuts.export")}
        </Button>
        <Button variant="ghost" onClick={() => fileInput.current?.click()}>
          {t("settings.shortcuts.import")}
        </Button>
        <input
          ref={fileInput}
          type="file"
          accept="application/json,.json"
          className="hidden"
          onChange={(e) => {
            void importFile(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      <p className="text-2xs text-fg-subtle">{t("settings.shortcuts.presetNote")}</p>
      <SearchField
        label={t("settings.shortcuts.search")}
        value={query}
        onChange={setQuery}
        className="w-full"
      />
      <div className="flex flex-col">
        {groups.map((group) => (
          <section key={group.category} className="flex flex-col pb-2">
            <h3 className="sticky top-0 z-10 bg-overlay py-1.5 text-2xs font-medium text-fg-subtle">
              {tk(`palette.categories.${group.category}`)}
            </h3>
            {group.entries.map((entry) => (
              <ShortcutRow
                key={entry.id}
                id={entry.id}
                label={entry.label}
                combos={bindings[entry.id] ?? []}
                custom={entry.id in overrides}
                capturing={capturing === entry.id}
                pending={capturing === entry.id ? pending : null}
                onCapture={() => {
                  setPending(null);
                  setCapturing(entry.id);
                }}
                onCancel={stopCapture}
                onForce={() => pending && assign(entry.id, pending.combo, true)}
                onClear={() => {
                  setUserOverrides(withActionCombos(overrides, entry.id, []));
                  flash();
                }}
                onReset={() => {
                  setUserOverrides(withoutOverride(overrides, entry.id));
                  flash();
                }}
              />
            ))}
          </section>
        ))}
        {groups.length === 0 && (
          <p className="py-6 text-center text-sm text-fg-muted">{t("settings.noResult")}</p>
        )}
      </div>
    </div>
  );
}

function ShortcutRow({
  id,
  label,
  combos,
  custom,
  capturing,
  pending,
  onCapture,
  onCancel,
  onForce,
  onClear,
  onReset,
}: {
  id: string;
  label: string;
  combos: string[];
  custom: boolean;
  capturing: boolean;
  pending: Pending | null;
  onCapture: () => void;
  onCancel: () => void;
  onForce: () => void;
  onClear: () => void;
  onReset: () => void;
}) {
  const { t } = useTranslation();
  const reduced = useReducedMotion() ?? false;
  const names = pending?.conflicts.map((other) => {
    const action = getAction(other);
    return action ? actionLabel(action) : other;
  });
  return (
    <div
      data-shortcut={id}
      className={`rounded-md px-2 py-1 transition-colors duration-(--dur-fast) ease-(--ease-out) ${
        capturing ? "bg-accent-subtle" : "hover:bg-hover"
      }`}
    >
      <div className="flex min-h-7 items-center gap-2">
        <span className="min-w-0 flex-1 truncate text-sm text-fg">{label}</span>
        {custom && !capturing && (
          <button
            type="button"
            aria-label={t("settings.shortcuts.reset", { action: label })}
            title={t("settings.shortcuts.reset", { action: label })}
            onClick={onReset}
            className="flex size-6 items-center justify-center rounded-md text-fg-muted hover:bg-pressed hover:text-fg"
          >
            <ResetIcon size={14} aria-hidden />
          </button>
        )}
        {capturing ? (
          <span className="flex items-center gap-2 text-2xs text-fg-muted">
            {pending ? (
              <kbd className="kbd">{formatCombo(pending.combo)}</kbd>
            ) : (
              t("settings.shortcuts.press")
            )}
            <button type="button" onClick={onCancel} className="text-fg-muted hover:text-fg">
              {t("dialogs.cancel")}
            </button>
          </span>
        ) : (
          <>
            <button
              type="button"
              aria-label={t("settings.shortcuts.change", { action: label })}
              onClick={onCapture}
              className="flex min-h-6 items-center gap-1 rounded-md px-1 hover:bg-pressed"
            >
              {combos.length > 0 ? (
                combos.map((combo) => (
                  <kbd key={combo} className="kbd">
                    {formatCombo(combo)}
                  </kbd>
                ))
              ) : (
                <span className="text-2xs text-fg-subtle">{t("settings.shortcuts.none")}</span>
              )}
            </button>
            {combos.length > 0 && (
              <button
                type="button"
                onClick={onClear}
                className="text-2xs text-fg-subtle hover:text-fg"
              >
                {t("settings.shortcuts.remove")}
              </button>
            )}
          </>
        )}
      </div>
      {pending && names && (
        // Petit « non » : la ligne bouge d'un côté à l'autre (transform), avec la raison dite.
        <m.div
          role="alert"
          initial={reduced ? { opacity: 0 } : { opacity: 0, x: 0 }}
          animate={reduced ? { opacity: 1 } : { opacity: 1, x: [0, -5, 5, -3, 0] }}
          transition={{ duration: reduced ? DUR.fast : 0.24, ease: EASE_OUT }}
          className="flex items-center gap-2 pt-1 pb-0.5 text-2xs text-danger"
        >
          <span className="min-w-0 flex-1">
            {t("settings.shortcuts.conflict", {
              combo: formatCombo(pending.combo),
              actions: names.join(", "),
            })}
          </span>
          <Button variant="primary" onClick={onForce}>
            {t("settings.shortcuts.reassign")}
          </Button>
        </m.div>
      )}
    </div>
  );
}
