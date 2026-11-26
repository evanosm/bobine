import { useTranslation } from "react-i18next";

/**
 * Validation commande par commande (V2, knowledge/12 « Validation ») : la liste des commandes
 * d'une proposition, cochables. Décocher retire la commande (nouveau dry-run immédiat) ;
 * cliquer son libellé amène le curseur de l'agent et la tête de lecture sur sa cible.
 * La commande que le curseur rejoue est surlignée.
 */
export function ProposalCommands({
  lines,
  unchecked,
  activeStep,
  onToggle,
  onFocus,
  max,
}: {
  lines: string[];
  unchecked: number[];
  activeStep: number | null;
  onToggle: (index: number) => void;
  onFocus: (index: number) => void;
  /** Nombre de lignes affichées (le reste est résumé). */
  max?: number;
}) {
  const { t } = useTranslation();
  const off = new Set(unchecked);
  const shown = max === undefined ? lines : lines.slice(0, max);
  return (
    <ul className="flex flex-col gap-px text-2xs" aria-label={t("proposal.commands")}>
      {shown.map((line, i) => (
        <li
          // biome-ignore lint/suspicious/noArrayIndexKey: une commande peut se répéter, l'ordre est stable
          key={i}
          className={`flex items-center gap-1.5 rounded-sm px-1 ${activeStep === i ? "bg-accent-subtle" : ""}`}
        >
          <input
            type="checkbox"
            className="accent-accent"
            checked={!off.has(i)}
            aria-label={t("proposal.keepCommand", { command: line })}
            onChange={() => onToggle(i)}
          />
          <button
            type="button"
            onClick={() => onFocus(i)}
            title={t("proposal.showCommand")}
            className={`min-w-0 flex-1 truncate py-0.5 text-left hover:text-fg ${off.has(i) ? "text-fg-subtle line-through" : "text-fg-muted"}`}
          >
            {line}
          </button>
        </li>
      ))}
      {max !== undefined && lines.length > max && (
        <li className="px-1 text-fg-subtle">{t("proposal.more", { count: lines.length - max })}</li>
      )}
    </ul>
  );
}
