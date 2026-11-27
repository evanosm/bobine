import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Behavior, BehaviorKind } from "../../bindings";
import { tk } from "../../i18n";
import { newId } from "../../lib/store";
import {
  addBehaviorCommand,
  BEHAVIOR_KINDS,
  BEHAVIOR_PARAMS,
  type BehaviorParam,
  MAX_BEHAVIORS,
} from "../../project/behaviors";
import { run } from "../../project/dispatch";
import { behaviorProp } from "../../project/props";
import { ChevronDownIcon, ChevronRightIcon, MoreIcon, PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Switch } from "../ui/Toggle";
import { BlockTitle } from "./FrameBlock";
import { type PropContext, PropField, type Selected } from "./PropField";

/** Affichage d'un paramètre : unité, facteur, pas, décimales. */
const DISPLAY: Record<string, { unit: string; scale: number; step: number; precision: number }> = {
  speed: { unit: "°/s", scale: 1, step: 1, precision: 0 },
  amplitude: { unit: "px", scale: 1, step: 1, precision: 0 },
  period: { unit: "s", scale: 1, step: 0.1, precision: 1 },
  rotation: { unit: "°", scale: 1, step: 0.5, precision: 1 },
  frequency: { unit: "Hz", scale: 1, step: 0.1, precision: 1 },
  scale: { unit: "%", scale: 1, step: 1, precision: 0 },
  amount: { unit: "%", scale: 100, step: 1, precision: 0 },
  decay: { unit: "", scale: 1, step: 0.1, precision: 1 },
};

/**
 * Comportements (0.6) : un mouvement sans keyframes ajouté au cadre du clip (rotation continue,
 * flotter, tremblement, dépassement). Ajout par préréglage, réglages compacts animables, un
 * interrupteur et un menu par ligne. Même calcul au rendu et dans l'overlay du viewer.
 */
export function BehaviorsBlock({
  target,
  context,
  keyframes,
}: {
  target: Selected;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const behaviors = target.clip.props.behaviors ?? [];
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const add = (kind: BehaviorKind) => {
    const id = newId();
    void run("history.addBehavior", [addBehaviorCommand([target.clip.id], kind, id)]).then((ok) => {
      if (ok) setOpen((current) => new Set(current).add(id));
    });
  };
  const addMenu = (
    <Menu>
      <MenuTrigger asChild>
        <button
          type="button"
          aria-label={t("behaviors.add")}
          title={t("behaviors.add")}
          disabled={behaviors.length >= MAX_BEHAVIORS}
          className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg disabled:text-fg-subtle"
        >
          <PlusIcon size={14} aria-hidden />
        </button>
      </MenuTrigger>
      <MenuContent align="end">
        {BEHAVIOR_KINDS.map((kind) => (
          <MenuItem key={kind} onSelect={() => add(kind)}>
            {tk(`behaviors.kinds.${kind}`)}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );

  return (
    <section data-section="inspector.behaviors" className="flex flex-col pb-6">
      <BlockTitle actions={addMenu}>{t("behaviors.title")}</BlockTitle>
      {behaviors.length === 0 ? (
        <p className="text-sm text-fg-muted">{t("behaviors.empty")}</p>
      ) : (
        <ol className="flex flex-col">
          {behaviors.map((behavior) => (
            <li key={behavior.id} className="border-b border-border last:border-b-0">
              <BehaviorRow
                target={target}
                behavior={behavior}
                open={open.has(behavior.id)}
                onToggle={() =>
                  setOpen((current) => {
                    const next = new Set(current);
                    if (next.has(behavior.id)) next.delete(behavior.id);
                    else next.add(behavior.id);
                    return next;
                  })
                }
                context={context}
                keyframes={keyframes}
              />
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

function BehaviorRow({
  target,
  behavior,
  open,
  onToggle,
  context,
  keyframes,
}: {
  target: Selected;
  behavior: Behavior;
  open: boolean;
  onToggle: () => void;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const name = tk(`behaviors.kinds.${behavior.kind}`);
  const set = (change: { enabled?: boolean; seed?: number }) =>
    void run("history.editBehavior", [
      {
        type: "SetBehavior",
        clips: [target.clip.id],
        behavior: behavior.id,
        params: {},
        enabled: change.enabled ?? null,
        seed: change.seed ?? null,
      },
    ]);
  const remove = () =>
    void run("history.removeBehavior", [
      { type: "RemoveBehavior", clips: [target.clip.id], behavior: behavior.id },
    ]);
  const seeded = behavior.kind === "wiggle" || behavior.kind === "float";
  const field = (param: BehaviorParam) => {
    const display = DISPLAY[param.key] ?? { unit: "", scale: 1, step: 1, precision: 1 };
    return (
      <PropField
        key={param.key}
        {...context}
        targets={[target]}
        prop={behaviorProp(behavior.id, param.key)}
        label={tk(`behaviors.params.${param.key}`)}
        unit={display.unit}
        scale={display.scale}
        step={display.step}
        precision={display.precision}
        min={param.min * display.scale}
        max={param.max * display.scale}
        defaultValue={param.default * display.scale}
        keyframes={keyframes}
        compact
      />
    );
  };

  return (
    <div className={behavior.enabled ? "" : "opacity-60"}>
      <div className="flex h-row items-center gap-1">
        <button
          type="button"
          onClick={onToggle}
          aria-expanded={open}
          className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-sm text-fg"
        >
          {open ? (
            <ChevronDownIcon size={12} aria-hidden className="text-fg-muted" />
          ) : (
            <ChevronRightIcon size={12} aria-hidden className="text-fg-muted" />
          )}
          <span className="truncate">{name}</span>
        </button>
        <button
          type="button"
          role="switch"
          aria-checked={behavior.enabled}
          aria-label={t("behaviors.enabled")}
          onClick={() => set({ enabled: !behavior.enabled })}
          className="no-press flex h-field items-center px-1"
        >
          <Switch on={behavior.enabled} />
        </button>
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("behaviors.more")}
              className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg"
            >
              <MoreIcon size={14} aria-hidden />
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            {seeded && (
              <MenuItem onSelect={() => set({ seed: (behavior.seed + 1) >>> 0 })}>
                {t("behaviors.reseed")}
              </MenuItem>
            )}
            {seeded && <MenuSeparator />}
            <MenuItem onSelect={remove}>{t("behaviors.remove")}</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {open && (
        <div className="grid grid-cols-2 gap-x-2 pb-2 pl-4.5">
          {BEHAVIOR_PARAMS[behavior.kind].map(field)}
        </div>
      )}
    </div>
  );
}
