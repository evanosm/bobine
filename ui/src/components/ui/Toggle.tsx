import { usePropLook } from "./propLook";

/**
 * Interrupteur de la DA : le même dans les menus (`MenuItem toggle`) et dans les panneaux.
 * `Switch` ne fait que dessiner ; l'état est porté par l'élément qui le contient.
 */
export function Switch({ on, className = "" }: { on: boolean; className?: string }) {
  return (
    <span
      aria-hidden
      className={`flex h-4 w-7 shrink-0 items-center rounded-full p-0.5 ${className} transition-colors duration-(--dur-fast) ease-(--ease-out) ${
        on ? "bg-accent" : "bg-field-hover"
      }`}
    >
      <span
        className={`size-3 rounded-full bg-white shadow-[var(--shadow-inset)] transition-transform duration-(--dur-fast) ease-(--ease-out) ${
          on ? "translate-x-3" : "translate-x-0"
        }`}
      />
    </span>
  );
}

/** Réglage activable : libellé à gauche, interrupteur à droite, toute la ligne cliquable. */
export function Toggle({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  const propLook = usePropLook();
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`no-press flex ${propLook ? "h-prop pl-1" : "h-row"} w-full items-center justify-between gap-2 text-left text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg disabled:text-fg-subtle`}
    >
      <span className="min-w-0 truncate">{label}</span>
      <Switch on={checked} />
    </button>
  );
}
