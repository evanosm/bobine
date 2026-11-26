import { useReducer } from "react";
import { actionLabel, getAction, isEnabled, isHidden } from "../../actions/registry";
import { bindingsStore, formatCombo } from "../../actions/shortcuts";
import { useStore } from "../../lib/store";
import { MenuItem } from "./Menu";

/** Une entrée de menu construite depuis le registre d'actions (libellé, raccourci, coche). */
export function ActionItem({ id }: { id: string }) {
  const bindings = useStore(bindingsStore);
  // Un interrupteur garde le menu ouvert : on redessine l'entrée après l'avoir basculé.
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const action = getAction(id);
  if (!action || isHidden(id)) return null;
  const combo = bindings[id]?.[0];
  return (
    <MenuItem
      onSelect={() => {
        action.run();
        redraw();
      }}
      disabled={!isEnabled(action)}
      shortcut={combo ? formatCombo(combo) : undefined}
      checked={action.checked?.()}
      toggle={action.toggle ?? false}
    >
      {actionLabel(action)}
    </MenuItem>
  );
}
