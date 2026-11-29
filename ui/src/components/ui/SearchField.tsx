import { SearchIcon } from "./icons";

/** Champ de recherche des tiroirs (Médias, Recherche, Effets) : même style `field` et loupe. */
export function SearchField({
  label,
  value,
  onChange,
  onEnter,
  className = "",
}: {
  /** Texte d'exemple, repris comme nom accessible. */
  label: string;
  value: string;
  onChange: (value: string) => void;
  /** Entrée dans le champ (le panneau Effets pose le premier résultat). */
  onEnter?: () => void;
  className?: string;
}) {
  return (
    <label className={`flex h-field min-w-0 items-center gap-2 field px-3 ${className}`}>
      <SearchIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
      <input
        className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg-subtle"
        placeholder={label}
        aria-label={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && onEnter) {
            e.preventDefault();
            onEnter();
          }
        }}
      />
    </label>
  );
}
