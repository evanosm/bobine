import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  ClipEffect,
  EffectInfo,
  EffectOptionInfo,
  EffectParamInfo,
  ParamUnit,
} from "../../bindings";
import { tk } from "../../i18n";
import { layoutStore, showLibraryTab } from "../../layout/store";
import { useStore, useStoreSelector } from "../../lib/store";
import { colorPickStore } from "../../project/colorPick";
import { run } from "../../project/dispatch";
import {
  duplicateCommands,
  type EffectChange,
  lutFileCommand,
  moveEffectCommand,
  presetCommand,
  removeEffectCommand,
  type StackOwner,
  setEffectCommand,
  stackEffects,
  stackFrozen,
} from "../../project/effectStack";
import { effectCatalogStore, loadEffectCatalog, matchingPreset } from "../../project/effects";
import { presetThumbId, presetThumbPlan, startPlanThumbs } from "../../project/effectThumbs";
import { playheadStore } from "../../project/playhead";
import { effectProp } from "../../project/props";
import { Button, IconButton } from "../ui/Button";
import { ColorInput } from "../ui/ColorInput";
import { ChevronDownIcon, ChevronRightIcon, EyedropperIcon, MoreIcon, PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { NumberField } from "../ui/NumberField";
import { PlanThumb } from "../ui/PlanThumb";
import { Segmented } from "../ui/Segmented";
import { Tiles } from "../ui/Tiles";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { openEffectsStore } from "../viewer/cornerPin";
import { CurvesEditor } from "./CurvesEditor";
import { BlockTitle } from "./FrameBlock";
import { sectionId } from "./inspectorSections";
import { LutFileRow } from "./LutFileRow";
import { type PropContext, PropField, type Selected } from "./PropField";

/**
 * Effets du clip (0.5, lot E2), d'un calque d'effets ou d'une piste (0.6-F, `owner`) : la pile,
 * dans l'ordre où elle s'applique. Chaque ligne a son interrupteur, son menu (dupliquer, monter,
 * descendre, réinitialiser, supprimer) et se glisse pour changer d'ordre ; dépliée, elle montre
 * les préréglages, trois ou quatre réglages compacts avec leurs losanges de keyframes, et le reste
 * sous « Avancé ». Une pile de piste a des valeurs fixes (pas de losanges) et se fige quand la
 * piste est verrouillée.
 */
export function EffectsBlock({
  owner,
  target,
  context,
  keyframes,
}: {
  owner: StackOwner;
  /** Le clip, pour les réglages animables ; `null` pour une piste. */
  target: Selected | null;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const catalog = useStore(effectCatalogStore);
  useEffect(() => void loadEffectCatalog(), []);
  const effects = stackEffects(owner);
  const frozen = stackFrozen(owner);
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
  const drag = useRowDrag(owner, frozen ? [] : effects);
  usePresetThumbs(owner, target, effects, open, catalog);
  // Les poignées du viewer (effet « coins ») n'existent que pour un effet ouvert ici.
  const targetId = target?.clip.id ?? null;
  useEffect(() => {
    openEffectsStore.set(targetId ? open : new Set());
    return () => openEffectsStore.set(new Set());
  }, [open, targetId]);

  return (
    <section data-section={sectionId("effects")} className="flex flex-col pb-4">
      {/* Sans effet : pas de section vide (Scène), une seule ligne pour en ajouter. */}
      {effects.length > 0 && <BlockTitle>{t("effects.title")}</BlockTitle>}
      {effects.length === 0 ? (
        <Button
          variant="ghost"
          icon={PlusIcon}
          className="self-start"
          onClick={() => showLibraryTab("effects")}
        >
          {t("effects.empty")}
        </Button>
      ) : (
        <ol className="flex flex-col" ref={drag.list}>
          {effects.map((effect, index) => {
            const info = catalog.find((i) => i.kind === effect.kind);
            return (
              <li key={effect.id} data-effect={effect.id} style={drag.style(effect.id)}>
                <EffectRow
                  owner={owner}
                  frozen={frozen}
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
function useRowDrag(owner: StackOwner, effects: ClipEffect[]) {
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
      if (to !== from) void moveEffect(owner, id, to);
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

function moveEffect(owner: StackOwner, effect: string, index: number) {
  return run("effects.history.move", [moveEffectCommand(owner, effect, index)]);
}

/** Change un effet (paramètres statiques, options, état) : une étape d'historique. */
function setEffect(owner: StackOwner, effect: ClipEffect, change: EffectChange) {
  return run("effects.history.set", [setEffectCommand(owner, effect.id, change)]);
}

function EffectRow({
  owner,
  frozen,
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
  owner: StackOwner;
  frozen: boolean;
  target: Selected | null;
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
      setEffectCommand(owner, effect.id, { enabled: !effect.enabled }),
    ]);
  const remove = () => void run("effects.history.remove", [removeEffectCommand(owner, effect.id)]);
  const duplicate = () => void run("effects.history.duplicate", duplicateCommands(owner, effect));
  const reset = (preset: string) =>
    void run("effects.history.preset", [presetCommand(owner, effect.id, preset)]);

  return (
    <div className={effect.enabled ? "" : "opacity-60"}>
      <div className="flex h-row items-center gap-1">
        <Tooltip label={frozen ? t("effects.trackLocked") : t("effects.dragToReorder")}>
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
          disabled={frozen}
          onClick={toggleEnabled}
          className="no-press flex h-field items-center px-1 disabled:opacity-50"
        >
          <Switch on={effect.enabled} />
        </button>
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              disabled={frozen}
              aria-label={t("effects.more")}
              className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg disabled:opacity-50"
            >
              <MoreIcon size={14} aria-hidden />
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem onSelect={duplicate}>{t("effects.duplicate")}</MenuItem>
            <MenuItem
              disabled={index === 0}
              onSelect={() => void moveEffect(owner, effect.id, index - 1)}
            >
              {t("effects.moveUp")}
            </MenuItem>
            <MenuItem
              disabled={index === count - 1}
              onSelect={() => void moveEffect(owner, effect.id, index + 1)}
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
          owner={owner}
          frozen={frozen}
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
export function unitDisplay(unit: ParamUnit): {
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
  owner,
  frozen,
  target,
  effect,
  info,
  context,
  keyframes,
  onPreset,
}: {
  owner: StackOwner;
  frozen: boolean;
  target: Selected | null;
  effect: ClipEffect;
  info: EffectInfo;
  context: PropContext;
  keyframes: boolean;
  onPreset: (preset: string) => void;
}) {
  const { t } = useTranslation();
  const [advanced, setAdvanced] = useState(false);
  // Option dont la pipette attend un clic sur l'image (cet effet seulement).
  const picking = useStoreSelector(colorPickStore, (p) =>
    p && p.effect === effect.id ? p.option : null,
  );
  const active = matchingPreset(effect, info);
  const simple = info.params.filter((p) => !p.advanced);
  const more = info.params.filter((p) => p.advanced);
  // Options affichées (couleur, courbe, mode) ; le look d'un filtre se choisit par ses préréglages.
  const options = info.options.filter((o) => !(effect.kind === "filter" && o.key === "look"));
  const simpleOptions = options.filter((o) => !o.advanced);
  const moreOptions = options.filter((o) => o.advanced);
  const hasMore = more.length > 0 || info.seeded || moreOptions.length > 0;
  const optionRow = (option: EffectOptionInfo) => {
    const value = effect.options?.[option.key] ?? option.default;
    const label = tk(`effects.params.${option.key}`);
    if (option.file) {
      return (
        <LutFileRow
          key={option.key}
          label={label}
          path={value}
          frozen={frozen}
          onPick={(path) =>
            void run("effects.history.lut", [lutFileCommand(owner, effect.id, path)])
          }
        />
      );
    }
    if (option.choices.length === 0) {
      return (
        <label
          key={option.key}
          className="flex h-row items-center justify-between gap-2 text-sm text-fg-muted"
        >
          {label}
          <span className="flex items-center gap-1">
            {/* Pipette (2026-11-29) : la couleur prise d'un clic sur l'image du viewer. */}
            <IconButton
              icon={EyedropperIcon}
              size="sm"
              label={t("effects.pick")}
              pressed={picking === option.key}
              disabled={frozen}
              onClick={() =>
                colorPickStore.set(
                  picking === option.key ? null : { owner, effect: effect.id, option: option.key },
                )
              }
            />
            <ColorInput
              value={value}
              onCommit={(hex) =>
                void setEffect(owner, effect, { options: { [option.key]: hex.slice(0, 7) } })
              }
            />
          </span>
        </label>
      );
    }
    return (
      <div
        key={option.key}
        className="flex min-h-row items-center justify-between gap-2 text-sm text-fg-muted"
      >
        {label}
        <Segmented
          size="sm"
          label={label}
          value={value}
          options={option.choices.map((choice) => ({
            value: choice,
            label: tk(`effects.choices.${choice}`),
            disabled: frozen,
          }))}
          onChange={(next) => void setEffect(owner, effect, { options: { [option.key]: next } })}
        />
      </div>
    );
  };
  const field = (param: EffectParamInfo) => {
    const display = unitDisplay(param.unit);
    const bounds = {
      unit: display.unit,
      step: display.step,
      precision: display.precision,
      min: (param.min ?? 0) * display.scale,
      max: (param.max ?? 0) * display.scale,
      defaultValue: (param.default ?? 0) * display.scale,
    };
    // Piste (0.6-F) : valeur fixe, un champ simple sans losange.
    if (!target) {
      const anim = effect.params[param.key];
      const value = anim?.type === "static" ? (anim.value ?? null) : null;
      return (
        <NumberField
          key={param.key}
          {...bounds}
          label={tk(`effects.params.${param.key}`)}
          value={value == null ? null : value * display.scale}
          disabled={frozen}
          compact
          onCommit={(v) =>
            void setEffect(owner, effect, { params: { [param.key]: v / display.scale } })
          }
        />
      );
    }
    return (
      <PropField
        key={param.key}
        {...context}
        {...bounds}
        targets={[target]}
        prop={effectProp(effect.id, param.key)}
        label={tk(`effects.params.${param.key}`)}
        scale={display.scale}
        keyframes={keyframes}
        compact
      />
    );
  };

  return (
    <div className="flex flex-col pb-2 pl-1">
      {info.presets.length > 1 && (
        // Préréglages en vignettes rendues par le moteur sur le plan en cours (`presetThumbPlan`).
        <fieldset disabled={frozen} className="contents">
          <Tiles
            label={t("effects.presetsLabel")}
            columns={3}
            thumbs
            active={active ?? null}
            onPick={onPreset}
            items={info.presets.map((preset) => ({
              id: preset.id,
              label:
                effect.kind === "filter"
                  ? tk(`effects.looks.${preset.id}`)
                  : tk(`effects.presets.${preset.id}`),
              content: <PlanThumb id={presetThumbId(effect.id, preset.id)} className="w-full" />,
            }))}
          />
        </fieldset>
      )}
      <div className="flex flex-col">
        {effect.kind === "curves" && (
          <CurvesEditor
            effect={effect}
            params={info.params}
            frozen={frozen}
            onCommit={(params) => void setEffect(owner, effect, { params })}
          />
        )}
        {simple.map(field)}
        {simpleOptions.map(optionRow)}
      </div>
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
            <div className="flex flex-col">
              {more.map(field)}
              {moreOptions.map(optionRow)}
              {info.seeded && (
                <NumberField
                  label={t("effects.params.seed")}
                  value={effect.seed}
                  unit=""
                  min={0}
                  defaultValue={effect.seed}
                  disabled={frozen}
                  compact
                  onCommit={(seed) =>
                    void setEffect(owner, effect, { seed: Math.max(0, Math.round(seed)) })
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

/**
 * Vignettes des préréglages des effets dépliés, rendues par le moteur sur le plan en cours. Une
 * seule planche pour toute la pile ; aucune quand le tiroir est ouvert (il a la sienne : jamais
 * deux planches à la fois, le rendu Rust abandonne la précédente).
 */
function usePresetThumbs(
  owner: StackOwner,
  target: Selected | null,
  effects: ClipEffect[],
  open: ReadonlySet<string>,
  catalog: EffectInfo[],
) {
  const drawerOpen = useStoreSelector(layoutStore, (state) => state.library.open);
  const shown = effects
    .filter((e) => open.has(e.id))
    .map((e) => ({
      id: e.id,
      presets: (catalog.find((i) => i.kind === e.kind)?.presets ?? []).map((p) => p.id),
    }))
    .filter((e) => e.presets.length > 1);
  const key = shown.map((e) => `${e.id}:${e.presets.join("|")}`).join(";");
  const latest = useRef({ owner, shown });
  latest.current = { owner, shown };
  const clip = target?.clip.id ?? null;
  useEffect(() => {
    if (drawerOpen || !key) return;
    return startPlanThumbs((_, sequence) =>
      presetThumbPlan(
        latest.current.owner,
        latest.current.shown,
        sequence,
        clip ? [clip] : [],
        playheadStore.get().seconds,
      ),
    );
  }, [drawerOpen, key, clip]);
}
