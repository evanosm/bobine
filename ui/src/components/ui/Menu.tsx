import * as Dropdown from "@radix-ui/react-dropdown-menu";
import type { ReactNode } from "react";
import { CheckIcon, ChevronRightIcon } from "./icons";
import { Switch } from "./Toggle";

/**
 * Menus déroulants (primitives Radix, accessibles au clavier, knowledge/04). Style DA :
 * `surface-raised`, ombre (élément flottant), rayon 6 px.
 */
export const Menu = Dropdown.Root;
export const MenuTrigger = Dropdown.Trigger;

const CONTENT =
  "float-in z-50 min-w-48 rounded-lg bg-overlay/95 p-1 text-sm text-fg shadow-[var(--shadow-float)] outline-none backdrop-blur-xl backdrop-saturate-150";
const ITEM =
  "flex h-8 cursor-default select-none items-center gap-2 rounded-md px-2.5 outline-none data-[disabled]:text-fg-subtle data-[highlighted]:bg-pressed";

export function MenuContent({
  children,
  align = "start",
  className = "",
}: {
  children: ReactNode;
  align?: "start" | "end";
  /** Largeur imposée (menu à contenu riche, comme celui du compte). */
  className?: string;
}) {
  return (
    <Dropdown.Portal>
      <Dropdown.Content
        className={`${CONTENT} ${className}`}
        sideOffset={4}
        align={align}
        collisionPadding={8}
      >
        {children}
      </Dropdown.Content>
    </Dropdown.Portal>
  );
}

/**
 * Une entrée de menu, sous trois formes :
 * - action simple (`checked` absent) : pas de colonne de coche, le texte part du bord ;
 * - choix exclusif (`checked`, thème, langue, layout) : coche à gauche, tout le groupe aligné ;
 * - réglage activable (`checked` + `toggle`) : interrupteur à droite, le menu reste ouvert
 *   pour qu'on voie l'état changer.
 */
export function MenuItem({
  children,
  shortcut,
  onSelect,
  disabled,
  checked,
  toggle = false,
  onHighlight,
}: {
  children: ReactNode;
  shortcut?: string | undefined;
  onSelect: () => void;
  disabled?: boolean | undefined;
  /** `undefined` = pas une case à cocher. */
  checked?: boolean | undefined;
  toggle?: boolean;
  /** Survol ou focus clavier de l'entrée (aperçu dans le viewer), puis sa fin. */
  onHighlight?: ((on: boolean) => void) | undefined;
}) {
  const label = (
    <>
      <span className="flex-1 truncate">{children}</span>
    </>
  );
  const kbd = shortcut && <kbd className="kbd ml-4 bg-transparent">{shortcut}</kbd>;
  if (checked === undefined) {
    return (
      <Dropdown.Item
        className={ITEM}
        onSelect={onSelect}
        disabled={disabled}
        onFocus={onHighlight && (() => onHighlight(true))}
        onBlur={onHighlight && (() => onHighlight(false))}
      >
        {label}
        {kbd}
      </Dropdown.Item>
    );
  }
  if (toggle) {
    return (
      <Dropdown.CheckboxItem
        className={ITEM}
        checked={checked}
        disabled={disabled}
        onSelect={(event) => {
          event.preventDefault();
          onSelect();
        }}
      >
        {label}
        {kbd}
        <Switch on={checked} className="ml-3" />
      </Dropdown.CheckboxItem>
    );
  }
  return (
    <Dropdown.CheckboxItem
      className={ITEM}
      checked={checked}
      disabled={disabled}
      onSelect={onSelect}
    >
      <span className="flex w-4 justify-center text-accent">
        <Dropdown.ItemIndicator className="check-pop flex">
          <CheckIcon size={14} aria-hidden />
        </Dropdown.ItemIndicator>
      </span>
      {label}
      {kbd}
    </Dropdown.CheckboxItem>
  );
}

export function MenuSeparator() {
  return <Dropdown.Separator className="-mx-1 my-1 h-px bg-border" />;
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return (
    <Dropdown.Label className="px-2 pt-1.5 pb-1 text-2xs text-fg-muted">{children}</Dropdown.Label>
  );
}

export function SubMenu({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <Dropdown.Sub>
      <Dropdown.SubTrigger className={ITEM}>
        <span className="flex-1">{label}</span>
        <ChevronRightIcon size={14} aria-hidden />
      </Dropdown.SubTrigger>
      <Dropdown.Portal>
        <Dropdown.SubContent className={CONTENT} sideOffset={2} collisionPadding={8}>
          {children}
        </Dropdown.SubContent>
      </Dropdown.Portal>
    </Dropdown.Sub>
  );
}
