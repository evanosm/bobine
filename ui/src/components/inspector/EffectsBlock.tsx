import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  ClipEffect,
  Command_Deserialize,
  EffectInfo,
  EffectParamInfo,
  ParamUnit,
} from "../../bindings";
import { tk } from "../../i18n";
import { showLibraryTab } from "../../layout/store";
import { newId, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import {
  effectCatalogStore,
  effectsOf,
  loadEffectCatalog,
  matchingPreset,
} from "../../project/effects";
import { effectProp } from "../../project/props";
import { Button } from "../ui/Button";
import { ColorInput } from "../ui/ColorInput";
import { ChevronDownIcon, ChevronRightIcon, MoreIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { NumberField } from "../ui/NumberField";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { BlockTitle } from "./FrameBlock";
import { sectionId } from "./inspectorSections";
import { type PropContext, PropField, type Selected } from "./PropField";

/**
 * Effets du clip (0.5, lot E2) : la pile, dans l'ordre où elle s'applique. Chaque ligne a son
 * interrupteur, son menu (dupliquer, monter, descendre, réinitialiser, supprimer) et se glisse
 * pour changer d'ordre ; dépliée, elle montre les préréglages, trois ou quatre réglages
 * compacts avec leurs losanges de keyframes, et le reste sous « Avancé ».
 */
export function EffectsBlock({
  target,
  context,
  keyframes,
}: {
  target: Selected;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const catalog = useStore(effectCatalogStore);
  useEffect(() => void loadEffectCatalog(), []);
  const effects = effectsOf(target.clip);
  // Une ou deux lignes : dépliées ; au-delà, repliées (la pile reste lisible).
  const [open, setOpen] = useState<ReadonlySet<string>>(
    () => new Set(effects.length <= 2 ? effects.map((e) => e.id) : []),
  );
  // Un effet qui arrive (glissé, cliqué, Bob) s'ouvre.
  const known = useRef(new Set(effects.map((e) => e.id)));
  useEffect(() => {
    const added = effects.filter((e) => !known.current.has(e.id)).map((e) => e.id);
    known.current = new Set(effects.map((e) => e.id));
    if (added.length > 0) setOpen((current) => new Set([...current, ...added]));
  }, [effects]);
  const drag = useRowDrag(target, effects);

  return (
    <section data-section={sectionId("effects")} className="flex flex-col pb-6">
      <BlockTitle>{t("effects.title")}</BlockTitle>
      {effects.length === 0 ? (
        <div className="flex items-center justify-between gap-2">
          <p className="text-sm text-fg-muted">{t("effects.empty")}</p>
          <Button variant="ghost" onClick={() => showLibraryTab("effects")}>
            {t("effects.browse")}
          </Button>
        </div>
      ) : (
        <ol className="flex flex-col" ref={drag.list}>
          {effects.map((effect, index) => {
            const info = catalog.find((i) => i.kind === effect.kind);
            return (
              <li
                key={effect.id}
                data-effect={effect.id}
                style={drag.style(effect.id)}
                className="border-b border-border last:border-b-0"
              >
                <EffectRow
                  target={target}
                  effect={effect}
                  info={info}
                  index={index}
                  count={effects.length}
                  open={open.has(effect.id)}
                  onToggle={() =>
                    setOpen((current) => {
                      const next = new Set(current);
                      if (next.has(effect.id)) next.delete(effect.id);
                      else next.add(effect.id);
                      return next;
                    })
                  }
                  onGrab={(e) => drag.start(e, effect.id)}
                  context={context}
                  keyframes={keyframes}
                />
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

/**
 * Glisser une ligne pour changer l'ordre de la pile : la ligne suit le pointeur (`transform`),
 * et au relâchement elle prend la place de la ligne dont elle a franchi le milieu.
 */
function useRowDrag(target: Selected, effects: ClipEffect[]) {
  const list = useRef<HTMLOListElement>(null);
  const [moving, setMoving] = useState<{ id: string; dy: number } | null>(null);

  const start = (e: ReactPointerEvent<HTMLElement>, id: string) => {
    if (e.button !== 0 || effects.length < 2) return;
    const rows = [...(list.current?.querySelectorAll<HTMLElement>("[data-effect]") ?? [])];
    const boxes = rows.map((row) => ({
      id: row.dataset.effect ?? "",
      top: row.getBoundingClientRect().top,
      height: row.getBoundingClientRect().height,
    }));
    const from = boxes.findIndex((b) => b.id === id);
    const self = boxes[from];
    if (!self) return;
    const startY = e.clientY;
    let dragging = false;
    const move = (ev: PointerEvent) => {
      const dy = ev.clientY - startY;
      if (!dragging && Math.abs(dy) < 4) return;
      dragging = true;
      setMoving({ id, dy });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setMoving(null);
      if (!dragging) return;
      // Le relâchement n'est pas un clic : la ligne ne se replie pas.
      const swallow = (click: MouseEvent) => click.stopPropagation();
      window.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => window.removeEventListener("click", swallow, true), 0);
      const middle = self.top + self.height / 2 + (ev.clientY - startY);
      // Nouvelle place : le nombre d'autres lignes dont le milieu est au-dessus.
      const to = boxes.filter((b) => b.id !== id && b.top + b.height / 2 < middle).length;
      if (to !== from) void moveEffect(target, id, to);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const style = (id: string) =>
    moving?.id === id
      ? { transform: `translateY(${moving.dy}px)`, position: "relative" as const, zIndex: 1 }
      : undefined;

  return { list, start, style };
}

function moveEffect(target: Selected, effect: string, index: number) {
  return run("effects.history.move", [{ type: "MoveEffect", clip: target.clip.id, effect, index }]);
}

/** Commande qui change un effet (paramètres statiques, options, état). */
function setEffect(
  target: Selected,
  effect: ClipEffect,
  change: {
    params?: Record<string, number>;
    options?: Record<string, string>;
    enabled?: boolean;
    seed?: number;
  },
): Command_Deserialize {
  return {
    type: "SetEffect",
    clips: [target.clip.id],
    effect: effect.id,
    params: change.params ?? {},
    options: change.options ?? {},
    enabled: change.enabled ?? null,
    seed: change.seed ?? null,
  };
}

function EffectRow({
  target,
  effect,
  info,
  index,
  count,
  open,
  onToggle,
  onGrab,
  context,
  keyframes,
}: {
  target: Selected;
  effect: ClipEffect;
  info: EffectInfo | undefined;
  index: number;
  count: number;
  open: boolean;
  onToggle: () => void;
  onGrab: (e: ReactPointerEvent<HTMLElement>) => void;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const name =
    effect.kind === "filter" && effect.options?.look
      ? `${tk(`effects.kinds.${effect.kind}`)} · ${tk(`effects.looks.${effect.options?.look}`)}`
      : tk(`effects.kinds.${effect.kind}`);
  const toggleEnabled = () =>
    void run(effect.enabled ? "effects.history.disable" : "effects.history.enable", [
      setEffect(target, effect, { enabled: !effect.enabled }),
    ]);
  const remove = () =>
    void run("effects.history.remove", [
      { type: "RemoveEffect", clips: [target.clip.id], effect: effect.id },
    ]);
  const duplicate = () =>
    void run("effects.history.duplicate", [
      { type: "DuplicateEffect", clip: target.clip.id, effect: effect.id, new_effect: newId() },
    ]);
  const reset = (preset: string) =>
    void run("effects.history.preset", [
      { type: "ApplyEffectPreset", clips: [target.clip.id], effect: effect.id, preset },
    ]);

  return (
    <div className={effect.enabled ? "" : "opacity-60"}>
      <div className="flex h-row items-center gap-1">
        <Tooltip label={t("effects.dragToReorder")}>
          <button
            type="button"
            onClick={onToggle}
            onPointerDown={onGrab}
            aria-expanded={open}
            className="flex min-w-0 flex-1 touch-none items-center gap-1.5 text-left text-sm text-fg"
          >
            {open ? (
              <ChevronDownIcon size={12} aria-hidden className="text-fg-muted" />
            ) : (
              <ChevronRightIcon size={12} aria-hidden className="text-fg-muted" />
            )}
            <span className="truncate">{name}</span>
          </button>
        </Tooltip>
        <button
          type="button"
          role="switch"
          aria-checked={effect.enabled}
          aria-label={t("effects.enabled")}
          onClick={toggleEnabled}
          className="no-press flex h-field items-center px-1"
        >
          <Switch on={effect.enabled} />
        </button>
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("effects.more")}
              className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg"
            >
              <MoreIcon size={14} aria-hidden />
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem onSelect={duplicate}>{t("effects.duplicate")}</MenuItem>
            <MenuItem
              disabled={index === 0}
              onSelect={() => void moveEffect(target, effect.id, index - 1)}
            >
              {t("effects.moveUp")}
            </MenuItem>
            <MenuItem
              disabled={index === count - 1}
              onSelect={() => void moveEffect(target, effect.id, index + 1)}
            >
              {t("effects.moveDown")}
            </MenuItem>
            {info && (
              <MenuItem onSelect={() => reset(currentLook(effect) ?? info.tap_in)}>
                {t("effects.reset")}
              </MenuItem>
            )}
            <MenuSeparator />
            <MenuItem onSelect={remove}>{t("effects.remove")}</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {open && info && (
        <EffectSettings
          target={target}
          effect={effect}
          info={info}
          context={context}
          keyframes={keyframes}
          onPreset={reset}
        />
      )}
    </div>
  );
}

/** Le look d'un filtre (réinitialiser garde le look choisi). */
function currentLook(effect: ClipEffect): string | null {
  return effect.kind === "filter" ? (effect.options?.look ?? null) : null;
}

/** Affichage d'une unité : texte, facteur, pas et décimales. */
function unitDisplay(unit: ParamUnit): {
  unit: string;
  scale: number;
  step: number;
  precision: number;
} {
  switch (unit) {
    case "signed":
      return { unit: "", scale: 100, step: 1, precision: 0 };
    case "fraction":
    case "percent":
      return { unit: "%", scale: unit === "fraction" ? 100 : 1, step: 1, precision: 0 };
    case "pixels":
      return { unit: "px", scale: 1, step: 1, precision: 0 };
    case "degrees":
      return { unit: "°", scale: 1, step: 0.1, precision: 1 };
    case "hertz":
      return { unit: "Hz", scale: 1, step: 0.1, precision: 1 };
    case "seconds":
      return { unit: "s", scale: 1, step: 0.05, precision: 2 };
    case "ev":
      return { unit: tk("effects.units.ev"), scale: 1, step: 0.05, precision: 2 };
    case "frames":
      return { unit: tk("effects.units.frames"), scale: 1, step: 1, precision: 0 };
  }
}

function EffectSettings({
  target,
  effect,
  info,
  context,
  keyframes,
  onPreset,
}: {
  target: Selected;
  effect: ClipEffect;
  info: EffectInfo;
  context: PropContext;
  keyframes: boolean;
  onPreset: (preset: string) => void;
}) {
  const { t } = useTranslation();
  const [advanced, setAdvanced] = useState(false);
  const active = matchingPreset(effect, info);
  const simple = info.params.filter((p) => !p.advanced);
  const more = info.params.filter((p) => p.advanced);
  const color = info.options.find((o) => o.choices.length === 0);
  const hasMore = more.length > 0 || effect.kind === "shake" || color != null;
  const field = (param: EffectParamInfo) => {
    const display = unitDisplay(param.unit);
    return (
      <PropField
        key={param.key}
        {...context}
        targets={[target]}
        prop={effectProp(effect.id, param.key)}
        label={tk(`effects.params.${param.key}`)}
        unit={display.unit}
        scale={display.scale}
        step={display.step}
        precision={display.precision}
        min={(param.min ?? 0) * display.scale}
        max={(param.max ?? 0) * display.scale}
        defaultValue={(param.default ?? 0) * display.scale}
        keyframes={keyframes}
        compact
      />
    );
  };

  return (
    <div className="flex flex-col pb-2 pl-4.5">
      {info.presets.length > 1 && (
        <div className="flex flex-wrap gap-1 py-1">
          {info.presets.map((preset) => (
            <PresetChip
              key={preset.id}
              selected={active === preset.id}
              onClick={() => onPreset(preset.id)}
            >
              {effect.kind === "filter"
                ? tk(`effects.looks.${preset.id}`)
                : tk(`effects.presets.${preset.id}`)}
            </PresetChip>
          ))}
        </div>
      )}
      <div className="grid grid-cols-2 gap-x-2">{simple.map(field)}</div>
      {hasMore && (
        <>
          <button
            type="button"
            aria-expanded={advanced}
            onClick={() => setAdvanced(!advanced)}
            className="flex h-row items-center gap-1.5 text-2xs font-semibold text-fg-muted hover:text-fg"
          >
            {advanced ? (
              <ChevronDownIcon size={12} aria-hidden />
            ) : (
              <ChevronRightIcon size={12} aria-hidden />
            )}
            {t("effects.advanced")}
          </button>
          {advanced && (
            <div className="grid grid-cols-2 gap-x-2">
              {more.map(field)}
              {color && (
                <label className="col-span-2 flex h-row items-center justify-between gap-2 text-sm text-fg-muted">
                  {t("effects.params.color")}
                  <ColorInput
                    value={effect.options?.[color.key] ?? color.default}
                    onCommit={(hex) =>
                      void run("effects.history.set", [
                        setEffect(target, effect, { options: { [color.key]: hex.slice(0, 7) } }),
                      ])
                    }
                  />
                </label>
              )}
              {effect.kind === "shake" && (
                <NumberField
                  label={t("effects.params.seed")}
                  value={effect.seed}
                  unit=""
                  min={0}
                  defaultValue={effect.seed}
                  compact
                  onCommit={(seed) =>
                    void run("effects.history.set", [
                      setEffect(target, effect, { seed: Math.max(0, Math.round(seed)) }),
                    ])
                  }
                />
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
}

function PresetChip({
  selected,
  onClick,
  children,
}: {
  selected: boolean;
  onClick: () => void;
  children: string;
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={`h-field rounded-md border px-2.5 text-left text-2xs text-fg ${
        selected
          ? "border-accent bg-accent-subtle"
          : "border-border bg-surface-raised hover:border-border-strong"
      }`}
    >
      {children}
    </button>
  );
}
