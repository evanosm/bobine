import type { ReactNode } from "react";
import { ChevronRightIcon } from "./icons";
import { SectionBody } from "./Section";

/**
 * Ligne `.prop` qui s'ouvre (Scène) : libellé à gauche, valeur courte en mono à droite, chevron
 * au bout ; le réglage détaillé se déplie dessous. `rowId` (attribut `data-row`) sert au focus
 * venu d'ailleurs (mini-barre, Bob).
 */
export function PropDisclosure({
  rowId,
  label,
  value,
  muted = false,
  open,
  onToggle,
  children,
}: {
  rowId: string;
  label: string;
  value: string;
  /** Rien de posé (« aucune ») : valeur en gris clair. */
  muted?: boolean;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  return (
    <div data-row={rowId} className="flex flex-col">
      <button
        type="button"
        aria-expanded={open}
        onClick={onToggle}
        className="no-press grid h-prop w-full min-w-0 grid-cols-[minmax(0,1fr)_auto_16px] items-center gap-2 rounded-row pl-1 text-left text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover"
      >
        <span className="truncate text-fg-muted">{label}</span>
        <span className={`truncate font-mono text-2xs ${muted ? "text-fg-subtle" : "text-fg"}`}>
          {value}
        </span>
        <ChevronRightIcon
          size={13}
          aria-hidden
          className={`text-fg-subtle transition-transform duration-(--dur-fast) ease-(--ease-out) ${open ? "rotate-90" : ""}`}
        />
      </button>
      <SectionBody open={open}>
        <div className="pt-1 pb-3">{children}</div>
      </SectionBody>
    </div>
  );
}
