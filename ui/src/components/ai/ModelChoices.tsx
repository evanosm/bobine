import { useTranslation } from "react-i18next";
import type { ModelId, ModelInfo } from "../../bindings";
import { tk } from "../../i18n";
import { CheckIcon } from "../ui/icons";
import { formatMegabytes } from "./models";

/**
 * Liste des modèles Whisper à choisir (fenêtres « Transcrire » et téléchargement de modèle) :
 * nom, description, « Installé » ou taille. Le bouton radio est caché, son rond dessiné ; l'anneau
 * de focus est posé sur la ligne entière.
 */
export function ModelChoices({
  name,
  models,
  choice,
  onChoose,
  locked,
}: {
  name: string;
  models: ModelInfo[];
  choice: ModelId;
  onChoose: (model: ModelId) => void;
  /** Choix figé (téléchargement en cours) : les autres lignes s'effacent. */
  locked: boolean;
}) {
  const { t, i18n } = useTranslation();
  return (
    <>
      {models.map((model) => {
        const selected = model.id === choice;
        return (
          <label
            key={model.id}
            className={`flex cursor-default items-center gap-3 rounded-lg px-3 py-2 transition-colors duration-(--dur-fast) ease-(--ease-out) has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-accent ${
              selected ? "bg-accent-subtle" : "hover:bg-field-hover"
            } ${locked && !selected ? "opacity-40" : ""}`}
          >
            <input
              type="radio"
              name={name}
              className="sr-only"
              checked={selected}
              onChange={() => onChoose(model.id)}
            />
            <span
              aria-hidden
              className={`flex size-4 shrink-0 items-center justify-center rounded-full border ${
                selected ? "border-accent bg-accent text-white" : "border-border-strong"
              }`}
            >
              {selected && <CheckIcon size={10} className="check-pop" />}
            </span>
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="text-sm text-fg">{tk(`models.names.${model.id}`)}</span>
              <span className="text-2xs text-fg-muted">{tk(`models.hints.${model.id}`)}</span>
            </span>
            <span className="tabular shrink-0 text-2xs text-fg-subtle">
              {model.installed
                ? t("models.installed")
                : formatMegabytes(model.size_bytes, i18n.language)}
            </span>
          </label>
        );
      })}
    </>
  );
}

/** Barre d'avancement ; `value` à `null` = pas encore de mesure (barre animée sans pourcentage). */
export function ModelProgress({ label, value }: { label: string; value: number | null }) {
  return (
    <div className="flex items-center gap-3">
      <span className="text-sm text-fg-muted">{label}</span>
      {value == null ? (
        <span className="ai-gradient-running h-1.5 flex-1 rounded-full" />
      ) : (
        <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-field">
          <span
            className="block h-full origin-left bg-accent transition-transform duration-(--dur-base) ease-(--ease-out)"
            style={{ transform: `scaleX(${value})` }}
          />
        </span>
      )}
      <span className="tabular w-10 text-right text-2xs text-fg-muted">
        {value == null ? "" : `${Math.round(value * 100)} %`}
      </span>
    </div>
  );
}
