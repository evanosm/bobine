import * as Context from "@radix-ui/react-context-menu";
import type { ReactElement, ReactNode } from "react";

/**
 * Menu contextuel commun (clic droit), au même style que `Menu` : une seule définition des
 * classes au lieu d'une copie par item (audit du 2026-11-24, panneau Médias).
 */
const CONTENT =
  "float-in z-50 min-w-48 rounded-lg bg-overlay/95 p-1 text-sm text-fg shadow-[var(--shadow-float)] outline-none backdrop-blur-xl backdrop-saturate-150";
const ITEM =
  "flex h-7 cursor-default select-none items-center gap-2 rounded-md px-2 outline-none data-[disabled]:text-fg-subtle data-[highlighted]:bg-pressed";

export function ContextMenu({ trigger, children }: { trigger: ReactElement; children: ReactNode }) {
  return (
    <Context.Root>
      <Context.Trigger asChild>{trigger}</Context.Trigger>
      <Context.Portal>
        <Context.Content className={CONTENT} collisionPadding={8}>
          {children}
        </Context.Content>
      </Context.Portal>
    </Context.Root>
  );
}

export function ContextItem({
  children,
  onSelect,
  disabled,
  danger = false,
}: {
  children: ReactNode;
  onSelect: () => void;
  disabled?: boolean;
  danger?: boolean;
}) {
  return (
    <Context.Item
      className={`${ITEM} ${danger ? "text-danger" : ""}`}
      onSelect={onSelect}
      disabled={disabled}
    >
      <span className="flex-1 truncate">{children}</span>
    </Context.Item>
  );
}

export function ContextSeparator() {
  return <Context.Separator className="-mx-1 my-1 h-px bg-border" />;
}
