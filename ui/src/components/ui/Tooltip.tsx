import * as RadixTooltip from "@radix-ui/react-tooltip";
import type { ReactElement, ReactNode } from "react";
import { formatCombo, shortcutFor } from "../../actions/shortcuts";

/**
 * Infobulle de la DA (élément flottant : `surface-raised`, ombre, rayon 6 px), avec le
 * raccourci de l'action quand il y en a un. Remplace l'attribut `title` natif, lent et
 * impossible à styler.
 */
export function Tooltip({
  label,
  actionId,
  side = "bottom",
  children,
}: {
  label: ReactNode;
  /** Action du registre : son raccourci (éventuellement personnalisé) est affiché. */
  actionId?: string | undefined;
  side?: "top" | "bottom" | "left" | "right";
  children: ReactElement;
}) {
  const combo = actionId ? shortcutFor(actionId) : undefined;
  return (
    <RadixTooltip.Root>
      <RadixTooltip.Trigger asChild>{children}</RadixTooltip.Trigger>
      <RadixTooltip.Portal>
        <RadixTooltip.Content
          side={side}
          sideOffset={6}
          collisionPadding={8}
          className="float-in z-50 flex max-w-64 items-center gap-2 rounded-md bg-overlay py-1 pr-1 pl-2 text-2xs font-medium text-fg shadow-[var(--shadow-float)]"
        >
          {label}
          {combo && <kbd className="kbd">{formatCombo(combo)}</kbd>}
        </RadixTooltip.Content>
      </RadixTooltip.Portal>
    </RadixTooltip.Root>
  );
}

/**
 * À placer une fois autour de l'app. Comme Figma : seule la première infobulle attend, les
 * suivantes s'ouvrent tout de suite tant que le pointeur passe d'un contrôle à l'autre.
 */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <RadixTooltip.Provider delayDuration={400} skipDelayDuration={800}>
      {children}
    </RadixTooltip.Provider>
  );
}
