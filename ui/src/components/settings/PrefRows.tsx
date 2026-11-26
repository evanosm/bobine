import { useTranslation } from "react-i18next";
import i18n, { tk } from "../../i18n";
import { ALL_PREF_DEFS } from "../../settings/defs";
import {
  type PrefDef,
  type PrefLevel,
  type PrefSection,
  setPref,
  usePref,
} from "../../settings/prefs";
import { NumberField } from "../ui/NumberField";
import { Section } from "../ui/Section";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { Applied, useApplied } from "./Applied";

/** Aide d'un réglage : la clé `<labelKey>Hint` si elle existe. */
export function hintOf(def: PrefDef): string | null {
  const key = `${def.labelKey}Hint`;
  return i18n.exists(key) ? tk(key) : null;
}

/** Texte cherchable d'un réglage (libellé, aide, choix), pour la recherche de la fenêtre. */
export function searchTextOf(def: PrefDef): string {
  const parts = [tk(def.labelKey), hintOf(def) ?? ""];
  if (def.type === "choice") for (const c of def.choices) parts.push(tk(c.labelKey));
  return parts.join(" ");
}

/**
 * Un réglage, dessiné d'après sa DÉFINITION seulement (booléen = interrupteur, nombre = champ
 * numérique, choix = contrôle segmenté ou liste) : un réglage déclaré par n'importe quel lot
 * apparaît sans écrire d'écran. Chaque changement est appliqué tout de suite et confirmé.
 */
export function PrefRow({ def }: { def: PrefDef }) {
  const [applied, flash] = useApplied();
  const hint = hintOf(def);
  const label = tk(def.labelKey);
  const change = (value: boolean | number | string) => {
    setPref(def.key, value);
    flash();
  };
  const row = (
    <div className="flex min-h-8 items-center gap-3">
      {def.type === "boolean" && <BoolControl def={def} label={label} onChange={change} />}
      {def.type === "number" && <NumberControl def={def} label={label} onChange={change} />}
      {def.type === "choice" && <ChoiceControl def={def} label={label} onChange={change} />}
      <Applied shown={applied} />
    </div>
  );
  // L'aide d'un réglage s'affiche au survol, jamais sous le contrôle (0.4.3).
  return (
    <div className="flex flex-col gap-0.5 py-1" data-pref={def.key}>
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

type ControlProps<T extends PrefDef["type"]> = {
  def: Extract<PrefDef, { type: T }>;
  label: string;
  onChange: (value: boolean | number | string) => void;
};

function BoolControl({ def, label, onChange }: ControlProps<"boolean">) {
  const on = usePref<boolean>(def.key);
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className="no-press flex min-h-8 flex-1 items-center justify-between gap-3 text-left text-sm text-fg hover:text-fg"
    >
      <span className="min-w-0">{label}</span>
      <Switch on={on} />
    </button>
  );
}

function NumberControl({ def, label, onChange }: ControlProps<"number">) {
  const value = usePref<number>(def.key);
  const precision = def.step !== undefined && def.step < 1 ? 2 : 0;
  return (
    <div className="min-w-0 flex-1">
      <NumberField
        label={label}
        value={value}
        unit={def.unitKey ? tk(def.unitKey) : ""}
        precision={precision}
        defaultValue={def.default}
        min={def.min}
        max={def.max}
        {...(def.step !== undefined ? { step: def.step } : {})}
        onCommit={(v) => onChange(v)}
      />
    </div>
  );
}

function ChoiceControl({ def, label, onChange }: ControlProps<"choice">) {
  const value = usePref<string>(def.key);
  const options = def.choices.map((c) => ({ value: c.value, label: tk(c.labelKey) }));
  return (
    <div className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-x-3 gap-y-1">
      <span className="text-sm text-fg">{label}</span>
      {def.choices.length <= 4 ? (
        <Segmented label={label} value={value} options={options} onChange={onChange} />
      ) : (
        <select
          aria-label={label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className="field h-7 max-w-56 px-2 text-sm text-fg"
        >
          {options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      )}
    </div>
  );
}

const LEVELS: PrefLevel[] = ["essential", "advanced", "expert"];

/**
 * Réglages d'une rubrique regroupés par niveau : l'Essentiel à plat, Avancé et Expert dans des
 * sections repliables (ouvertes d'office selon « Détail de l'interface »). Avec `flat` (résultats
 * de recherche), tout est montré sans repli.
 */
export function PrefList({
  defs,
  idPrefix,
  flat = false,
}: {
  defs: readonly PrefDef[];
  idPrefix: string;
  flat?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      {LEVELS.map((level) => {
        const group = defs.filter((def) => def.level === level);
        if (group.length === 0) return null;
        const rows = group.map((def) => <PrefRow key={def.key} def={def} />);
        if (level === "essential" || flat) return <div key={level}>{rows}</div>;
        return (
          <Section
            key={level}
            id={`settings.${idPrefix}.${level}`}
            title={t(`settings.levels.${level}`)}
            level={level}
          >
            {rows}
          </Section>
        );
      })}
    </>
  );
}

/** Réglages déclarés pour une rubrique (tous les lots, dans l'ordre des définitions). */
export function defsOf(section: PrefSection): PrefDef[] {
  return ALL_PREF_DEFS.filter((def) => def.section === section);
}
