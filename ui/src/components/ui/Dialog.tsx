import * as RadixDialog from "@radix-ui/react-dialog";
import type { ReactNode } from "react";

// Classes écrites en entier : Tailwind ne voit pas les noms construits.
const WIDTH = { sm: "w-80", md: "w-[520px]", lg: "w-[640px]" } as const;

/**
 * Dialog modal de la DA (refonte UI) : voile, entrée depuis `scale(0.96)` + opacité, sortie
 * plus courte (`.dialog-in`), titre 15 px, actions en bas à droite. Tous les dialogs passent
 * par lui ; Radix garde le focus, Échap et le clic hors du dialog.
 */
export function Dialog({
  open = true,
  onClose,
  title,
  description,
  actions,
  children,
  width = "md",
  placement = "center",
  focusFirst = true,
}: {
  open?: boolean;
  onClose: () => void;
  title: ReactNode;
  /** Une phrase sous le titre (lue par les lecteurs d'écran comme description). */
  description?: ReactNode;
  /** Boutons du bas, l'action principale en dernier. */
  actions?: ReactNode;
  children?: ReactNode;
  width?: keyof typeof WIDTH;
  /** `top` : au tiers haut, pour un petit dialog de saisie (le clavier vise le haut). */
  placement?: "center" | "top";
  /** `false` : le focus reste sur le dialog à l'ouverture (son premier bouton arrêterait un envoi). */
  focusFirst?: boolean;
}) {
  return (
    <RadixDialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <RadixDialog.Portal>
        <RadixDialog.Overlay className="scrim-fade fixed inset-0 z-50 bg-scrim" />
        <RadixDialog.Content
          {...(description ? {} : { "aria-describedby": undefined })}
          {...(focusFirst ? {} : { onOpenAutoFocus: (e: Event) => e.preventDefault() })}
          // `film-glow` : lueur rouge très douce dans le coin, comme les encarts du site.
          className={`dialog-in film-glow fixed left-1/2 z-50 flex max-h-[85dvh] -translate-x-1/2 flex-col gap-5 overflow-y-auto rounded-xl bg-overlay p-6 shadow-[var(--shadow-float)] ${
            placement === "top" ? "top-1/3" : "top-1/2 -translate-y-1/2"
          } ${WIDTH[width]}`}
        >
          <header className="flex flex-col gap-1">
            <RadixDialog.Title className="text-md font-semibold">{title}</RadixDialog.Title>
            {description && (
              <RadixDialog.Description className="text-sm text-fg-muted">
                {description}
              </RadixDialog.Description>
            )}
          </header>
          {children}
          {actions && <footer className="flex justify-end gap-2">{actions}</footer>}
        </RadixDialog.Content>
      </RadixDialog.Portal>
    </RadixDialog.Root>
  );
}
