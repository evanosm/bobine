import type { ButtonHTMLAttributes, ReactNode } from "react";
import type { Icon } from "./icons";
import { Tooltip } from "./Tooltip";

/**
 * Boutons de la DA Bobine (knowledge/11) : hauteur et rayon des tokens (`h-field`, `rounded-md`). Le
 * rouge (`primary`) est rare : une seule action principale par zone.
 */
type Variant = "primary" | "secondary" | "ghost";

const VARIANTS: Record<Variant, string> = {
  primary:
    "bg-accent-solid font-medium text-accent-fg shadow-[var(--shadow-primary)] hover:bg-accent-solid-hover active:bg-accent-solid-pressed",
  secondary:
    "bg-surface-raised font-medium text-fg shadow-[var(--shadow-control)] hover:bg-secondary-hover active:bg-pressed",
  ghost: "text-fg-muted hover:bg-hover hover:text-fg active:bg-pressed",
};

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: Variant;
  icon?: Icon;
  children?: ReactNode;
  /** `lg` : action principale d’un écran (Exporter dans la barre du haut). */
  size?: "md" | "lg";
};

export function Button({
  variant = "secondary",
  icon: Icon,
  children,
  size = "md",
  className = "",
  ...rest
}: ButtonProps) {
  return (
    <button
      type="button"
      className={`press inline-flex shrink-0 items-center gap-1.5 text-sm ${size === "lg" ? "h-10 rounded-lg px-4" : "h-field rounded-md px-3"} transition-colors duration-(--dur-fast) ease-(--ease-out) disabled:pointer-events-none disabled:opacity-40 ${VARIANTS[variant]} ${className}`}
      {...rest}
    >
      {Icon && <Icon size={16} aria-hidden />}
      {children}
    </button>
  );
}

type IconButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  icon: Icon;
  /** Libellé accessible ET infobulle (aucun texte dans les icônes, knowledge/04). */
  label: string;
  /** Bouton bascule : état actif en couleur d'accent. */
  pressed?: boolean | undefined;
  size?: "sm" | "md";
  /** Action du registre : son raccourci est affiché dans l'infobulle. */
  actionId?: string | undefined;
};

export function IconButton({
  icon: Icon,
  label,
  pressed,
  size = "md",
  className = "",
  actionId,
  ...rest
}: IconButtonProps) {
  const box = size === "sm" ? "size-6" : "size-field";
  const state =
    pressed === undefined
      ? "text-fg-muted hover:text-fg"
      : pressed
        ? "text-accent hover:text-accent-hover"
        : "text-fg-muted hover:text-fg";
  return (
    <Tooltip label={label} actionId={actionId}>
      <button
        type="button"
        aria-label={label}
        aria-pressed={pressed}
        className={`inline-flex ${box} shrink-0 items-center justify-center rounded-md transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover active:bg-pressed data-[state=open]:bg-pressed data-[state=open]:text-fg disabled:pointer-events-none disabled:opacity-40 ${state} ${className}`}
        {...rest}
      >
        <Icon size={16} aria-hidden />
      </button>
    </Tooltip>
  );
}

/** Badge (forme pilule autorisée pour les badges seulement). */
export function Badge({
  children,
  tone = "neutral",
  title,
}: {
  children: ReactNode;
  tone?: "neutral" | "warning" | "info" | "ok" | "danger";
  title?: string;
}) {
  const tones = {
    neutral: "bg-surface-raised text-fg-muted",
    warning: "bg-warning/15 text-warning",
    info: "bg-info/15 text-info",
    ok: "bg-ok/15 text-ok",
    danger: "bg-accent-subtle text-danger-fg",
  } as const;
  return (
    <span
      title={title}
      className={`inline-flex h-4 items-center gap-1 rounded-full px-1.5 text-2xs font-medium ${tones[tone]}`}
    >
      {children}
    </span>
  );
}
