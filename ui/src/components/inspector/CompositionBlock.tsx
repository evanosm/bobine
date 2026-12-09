import { useTranslation } from "react-i18next";
import type { Clip, CompositionValue, CompositionVariable } from "../../bindings";
import { run } from "../../project/dispatch";
import { ColorInput } from "../ui/ColorInput";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Section } from "../ui/Section";
import { Toggle } from "../ui/Toggle";

const FIELD = "h-field w-full field px-2 text-sm";

/**
 * Réglages d'une composition HyperFrames (0.9) : ceux que la page déclare, avec leurs bornes et
 * leurs choix. Chaque changement est UNE étape d'annulation (`SetCompositionValues`) ; une valeur
 * remise au défaut de la page sort du clip. Le rendu en cache suit (un autre fichier par valeurs).
 */
export function CompositionBlock({
  clip,
  variables,
}: {
  clip: Clip;
  variables: CompositionVariable[];
}) {
  const { t } = useTranslation();
  if (variables.length === 0) return null;
  const values = clip.props.composition_values ?? {};

  const set = (variable: CompositionVariable, value: CompositionValue) => {
    const next: { [key: string]: CompositionValue } = { ...values };
    if (value === variable.default) delete next[variable.id];
    else next[variable.id] = value;
    void run("history.compositionValues", [
      { type: "SetCompositionValues", clip: clip.id, values: next },
    ]);
  };

  return (
    <Section id="clip.composition" title={t("composition.settings")}>
      {variables.map((variable) => {
        const value = values[variable.id] ?? variable.default;
        return (
          <VariableField
            key={variable.id}
            variable={variable}
            value={value}
            onCommit={(v) => set(variable, v)}
          />
        );
      })}
    </Section>
  );
}

function VariableField({
  variable,
  value,
  onCommit,
}: {
  variable: CompositionVariable;
  value: CompositionValue;
  onCommit: (value: CompositionValue) => void;
}) {
  const label = variable.label || variable.id;
  switch (variable.type) {
    case "number":
      return (
        <NumberField
          label={label}
          value={typeof value === "number" ? value : null}
          unit=""
          defaultValue={typeof variable.default === "number" ? variable.default : 0}
          onCommit={onCommit}
          {...(variable.step ? { step: variable.step } : {})}
          min={variable.min ?? undefined}
          max={variable.max ?? undefined}
        />
      );
    case "boolean":
      return <Toggle label={label} checked={value === true} onChange={onCommit} />;
    case "color":
      return (
        <Row label={label} labelWidth="md" className="h-prop">
          <ColorInput
            aria-label={label}
            value={typeof value === "string" ? value : "#000000"}
            onCommit={onCommit}
          />
        </Row>
      );
    case "enum":
      return (
        <Row label={label} labelWidth="md" className="h-prop">
          <select
            aria-label={label}
            className={FIELD}
            value={String(value ?? "")}
            onChange={(e) => onCommit(e.target.value)}
          >
            {variable.options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label || option.value}
              </option>
            ))}
          </select>
        </Row>
      );
    default:
      // Texte, police (nom de famille) et image (adresse du fichier) : saisis en texte.
      return (
        <Row label={label} labelWidth="md" className="h-prop">
          <input
            aria-label={label}
            className={FIELD}
            defaultValue={String(value ?? "")}
            key={String(value ?? "")}
            onBlur={(e) => {
              if (e.target.value !== String(value ?? "")) onCommit(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
            }}
          />
        </Row>
      );
  }
}
