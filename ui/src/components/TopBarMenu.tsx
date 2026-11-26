import { Fragment, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MENU_SPEC, type MenuEntry, SEPARATOR } from "../actions/nativeMenu";
import { allActions, isHidden, useActions } from "../actions/registry";
import { tk } from "../i18n";
import { layoutStore, switchWorkspace, useLayout, userLayoutId } from "../layout/store";
import { deleteNamedLayoutUndoable } from "../layout/undoable";
import { ActionItem } from "./ui/ActionItem";
import { MoreIcon } from "./ui/icons";
import { Menu, MenuContent, MenuSeparator, MenuTrigger, SubMenu } from "./ui/Menu";
import { Tooltip } from "./ui/Tooltip";

/**
 * Menu « … » de la barre sous Windows (R-2, audit du 2026-11-24) : les menus de `MENU_SPEC`, la
 * même description que le menu natif de macOS, rendus en sous-menus. Les entrées fournies par le
 * système (`native`) n'ont pas d'équivalent ici et sont sautées. Sous macOS ce composant n'est
 * pas monté.
 */
const SEP = Symbol("separator");

function nodes(entries: MenuEntry[], keyPrefix: string): ReactNode[] {
  const out: (ReactNode | typeof SEP)[] = [];
  entries.forEach((entry, index) => {
    const key = `${keyPrefix}.${index}`;
    if (entry === SEPARATOR) out.push(SEP);
    else if (typeof entry === "string") {
      if (!isHidden(entry)) out.push(<ActionItem key={key} id={entry} />);
    } else if ("native" in entry) {
      // Fourni par le système : rien à afficher ici.
    } else if ("prefix" in entry) {
      for (const action of allActions()) {
        if (action.id.startsWith(entry.prefix) && !isHidden(action.id)) {
          out.push(<ActionItem key={action.id} id={action.id} />);
        }
      }
    } else {
      const inner = nodes(entry.items, key);
      if (inner.length > 0) {
        out.push(
          <SubMenu key={key} label={tk(entry.submenu)}>
            {inner}
          </SubMenu>,
        );
      }
    }
  });
  // Pas de séparateur en tête, en fin ni doublé (une action absente en laisse).
  const tidy: ReactNode[] = [];
  out.forEach((node, i) => {
    if (node !== SEP) {
      tidy.push(node);
    } else if (tidy.length > 0 && out[i - 1] !== SEP && i < out.length - 1) {
      // biome-ignore lint/suspicious/noArrayIndexKey: liste statique, jamais réordonnée
      tidy.push(<MenuSeparator key={`${keyPrefix}.sep.${i}`} />);
    }
  });
  return tidy;
}

export function AppMenu({ home }: { home: boolean }) {
  const { t } = useTranslation();
  const bar = MENU_SPEC.filter((menu) => menu.labelKey !== "app.name");
  const app = MENU_SPEC.find((menu) => menu.labelKey === "app.name");
  // Sur l'accueil, seulement les menus qui servent sans projet.
  const shown = home
    ? bar.filter((menu) => ["menu.file", "menu.help"].includes(menu.labelKey))
    : bar;
  return (
    <Menu>
      <Tooltip label={t("topbar.more")}>
        <MenuTrigger asChild>
          <button
            type="button"
            aria-label={t("topbar.more")}
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg data-[state=open]:bg-pressed data-[state=open]:text-fg"
          >
            <MoreIcon size={16} aria-hidden />
          </button>
        </MenuTrigger>
      </Tooltip>
      <MenuContent>
        {app && nodes(app.items, "app")}
        {app && <MenuSeparator />}
        {shown.map((menu) => (
          <Fragment key={menu.labelKey}>
            <SubMenu label={tk(menu.labelKey)}>{nodes(menu.items, menu.labelKey)}</SubMenu>
          </Fragment>
        ))}
      </MenuContent>
    </Menu>
  );
}

/**
 * Actions des espaces de travail enregistrés par l'utilisateur et de leur gestion : elles
 * rejoignent le registre, donc le menu Présentation, la palette et le menu « … » de Windows
 * (qui ne les avaient que dans l'ancien sous-menu « Espaces pro »).
 */
export function useLayoutActions(onSave: () => void): void {
  const state = useLayout();
  const userName = state.active.startsWith("user:") ? state.active.slice(5) : null;
  useActions([
    ...Object.keys(state.named).map((name) => ({
      id: `workspace.named.${name}`,
      labelKey: "actions.window.workspace",
      labelValues: { name },
      group: "window" as const,
      run: () => switchWorkspace(userLayoutId(name)),
      checked: () => layoutStore.get().active === userLayoutId(name),
    })),
    {
      id: "window.saveLayout",
      labelKey: "layouts.save",
      group: "window" as const,
      run: onSave,
    },
    {
      id: "window.deleteLayout",
      labelKey: "layouts.deleteCurrent",
      group: "window" as const,
      run: () => userName && deleteNamedLayoutUndoable(userName),
      enabled: () => layoutStore.get().active.startsWith("user:"),
    },
  ]);
}
