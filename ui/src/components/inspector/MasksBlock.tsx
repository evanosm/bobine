import { useTranslation } from "react-i18next";
import type { Mask, MaskMode } from "../../bindings";
import { tk } from "../../i18n";
import { newId, useStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { useGraphicSizes } from "../../project/graphicSizes";
import {
  addMaskCommand,
  MASK_MODES,
  MAX_MASKS,
  maskBase,
  maskPathAt,
  type QuickMask,
  quickMaskPath,
  toBezierPath,
} from "../../project/masks";
import { maskProp } from "../../project/props";
import { useProject, useSequence } from "../../project/useProject";
import { secondsToFlicks, snapToFrame } from "../../time";
import { KeyframeIcon, KeyframeOutlineIcon, MoreIcon, PlusIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import { Row } from "../ui/Row";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Toggle";
import { maskEditStore, penStore } from "../viewer/pen";
import { BlockTitle } from "./FrameBlock";
import { type PropContext, PropField, type Selected } from "./PropField";

/**
 * Masques (0.6) d'un clip image ou d'un calque d'effets : ajout par forme rapide (rectangle,
 * ellipse, aux 3/5 du calque) ou à la plume dans le viewer, puis par masque : mode, inverser,
 * adoucir, opacité, expansion (animables). Cliquer un masque montre ses points dans le viewer.
 */
export function MasksBlock({
  target,
  context,
  keyframes,
}: {
  target: Selected;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const project = useProject();
  const sequence = useSequence();
  const sizes = useGraphicSizes();
  const editing = useStore(maskEditStore);
  const clip = target.clip;
  const masks = clip.props.masks ?? [];
  const full = masks.length >= MAX_MASKS;
  const base = project && sequence ? maskBase(clip, sequence, project.media, sizes) : null;

  const addQuick = (kind: QuickMask) => {
    if (!base) return;
    const id = newId();
    void run("history.addMask", [addMaskCommand(clip.id, quickMaskPath(kind, base), id)]).then(
      (ok) => {
        if (ok) maskEditStore.set({ clip: clip.id, mask: id });
      },
    );
  };

  const addMenu = (
    <Menu>
      <MenuTrigger asChild>
        <button
          type="button"
          aria-label={t("masks.add")}
          title={t("masks.add")}
          disabled={full}
          className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg disabled:text-fg-subtle"
        >
          <PlusIcon size={14} aria-hidden />
        </button>
      </MenuTrigger>
      <MenuContent align="end">
        <MenuItem disabled={!base} onSelect={() => addQuick("rectangle")}>
          {t("masks.rectangle")}
        </MenuItem>
        <MenuItem disabled={!base} onSelect={() => addQuick("ellipse")}>
          {t("masks.ellipse")}
        </MenuItem>
        <MenuItem onSelect={() => penStore.set({ kind: "mask", clip: clip.id })}>
          {t("masks.pen")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );

  return (
    <section data-section="inspector.masks" className="flex flex-col pb-6">
      <BlockTitle actions={addMenu}>{t("masks.title")}</BlockTitle>
      {masks.length === 0 ? (
        <p className="text-sm text-fg-muted">
          {t(clip.source.type === "adjustment" ? "masks.emptyAdjustment" : "masks.empty")}
        </p>
      ) : (
        <ol className="flex flex-col">
          {masks.map((mask, index) => (
            <li key={mask.id} className="border-b border-border last:border-b-0">
              <MaskRow
                target={target}
                mask={mask}
                index={index}
                count={masks.length}
                active={editing?.clip === clip.id && editing.mask === mask.id}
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

function MaskRow({
  target,
  mask,
  index,
  count,
  active,
  context,
  keyframes,
}: {
  target: Selected;
  mask: Mask;
  index: number;
  count: number;
  active: boolean;
  context: PropContext;
  keyframes: boolean;
}) {
  const { t } = useTranslation();
  const clip = target.clip.id;
  const enabled = mask.enabled !== false;
  const set = (change: {
    mode?: MaskMode;
    inverted?: boolean;
    enabled?: boolean;
    index?: number;
  }) =>
    void run("history.editMask", [
      {
        type: "SetMask",
        clip,
        mask: mask.id,
        mode: change.mode ?? null,
        inverted: change.inverted ?? null,
        enabled: change.enabled ?? null,
        index: change.index ?? null,
      },
    ]);
  const remove = () => {
    if (active) maskEditStore.set(null);
    void run("history.removeMask", [{ type: "RemoveMask", clip, mask: mask.id }]);
  };
  const field = (
    param: "feather" | "opacity" | "expansion",
    display: { unit: string; scale: number; min: number; max: number; fallback: number },
  ) => (
    <PropField
      {...context}
      targets={[target]}
      prop={maskProp(mask.id, param)}
      label={tk(`masks.params.${param}`)}
      unit={display.unit}
      scale={display.scale}
      step={1}
      precision={0}
      min={display.min}
      max={display.max}
      defaultValue={display.fallback}
      keyframes={keyframes}
      compact
    />
  );

  return (
    <div className={enabled ? "" : "opacity-60"}>
      <div className="flex h-row items-center gap-1">
        <button
          type="button"
          aria-pressed={active}
          title={t("masks.edit")}
          onClick={() => maskEditStore.set(active ? null : { clip, mask: mask.id })}
          className={`min-w-0 flex-1 truncate text-left text-sm ${active ? "text-accent" : "text-fg"}`}
        >
          {t("masks.name", { n: index + 1 })}
        </button>
        <button
          type="button"
          role="switch"
          aria-checked={enabled}
          aria-label={t("masks.enabled")}
          onClick={() => set({ enabled: !enabled })}
          className="no-press flex h-field items-center px-1"
        >
          <Switch on={enabled} />
        </button>
        <Menu>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("masks.more")}
              className="flex h-field w-6 items-center justify-center text-fg-muted hover:text-fg"
            >
              <MoreIcon size={14} aria-hidden />
            </button>
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem disabled={index === 0} onSelect={() => set({ index: index - 1 })}>
              {t("masks.moveUp")}
            </MenuItem>
            <MenuItem disabled={index >= count - 1} onSelect={() => set({ index: index + 1 })}>
              {t("masks.moveDown")}
            </MenuItem>
            <MenuSeparator />
            <MenuItem onSelect={remove}>{t("masks.remove")}</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      <div className="flex flex-col gap-1 pb-2">
        <Row label={t("masks.mode")}>
          <Segmented<MaskMode>
            size="sm"
            value={mask.mode ?? "add"}
            options={MASK_MODES.map((mode) => ({ value: mode, label: tk(`masks.modes.${mode}`) }))}
            onChange={(mode) => set({ mode })}
          />
        </Row>
        <Row label={t("masks.params.path")}>
          <PathKey target={target} mask={mask} context={context} />
        </Row>
        <Row label={t("masks.inverted")}>
          <button
            type="button"
            role="switch"
            aria-checked={mask.inverted === true}
            aria-label={t("masks.inverted")}
            onClick={() => set({ inverted: !mask.inverted })}
            className="no-press flex h-field items-center"
          >
            <Switch on={mask.inverted === true} />
          </button>
        </Row>
        <div className="grid grid-cols-2 gap-x-2">
          {field("feather", { unit: "px", scale: 1, min: 0, max: 1000, fallback: 0 })}
          {field("opacity", { unit: "%", scale: 100, min: 0, max: 100, fallback: 100 })}
          {field("expansion", { unit: "px", scale: 1, min: -1000, max: 1000, fallback: 0 })}
        </div>
      </div>
    </div>
  );
}

/**
 * Losange du tracé d'un masque : poser une keyframe du tracé à la tête de lecture (le tracé
 * s'anime ensuite point à point, `SetMaskPath`), ou retirer celle qui y est.
 */
function PathKey({
  target,
  mask,
  context,
}: {
  target: Selected;
  mask: Mask;
  context: PropContext;
}) {
  const { t } = useTranslation();
  const clip = target.clip;
  const at = secondsToFlicks(snapToFrame(context.seconds, context.fps)) - clip.timeline_start;
  const local = Math.min(Math.max(0, at), clip.duration);
  const keys = mask.path.type === "keyframed" ? mask.path.value : [];
  const here = keys.some((k) => k.time === local);
  const toggle = () => {
    if (here) {
      void run("history.editMask", [
        {
          type: "RemoveKeyframe",
          clip: clip.id,
          prop: maskProp(mask.id, "path"),
          time: local,
        },
      ]);
      return;
    }
    void run("history.editMask", [
      {
        type: "SetMaskPath",
        clip: clip.id,
        mask: mask.id,
        path: toBezierPath(maskPathAt(mask, local)),
        time: local,
        easing: null,
      },
    ]);
  };
  return (
    <button
      type="button"
      aria-pressed={here}
      aria-label={here ? t("inspector.removeKeyframe") : t("inspector.addKeyframe")}
      title={here ? t("inspector.removeKeyframe") : t("inspector.addKeyframe")}
      onClick={toggle}
      className={`flex h-field w-6 items-center justify-center ${here ? "text-accent" : keys.length > 0 ? "text-fg" : "text-fg-subtle hover:text-fg"}`}
    >
      {here ? (
        <KeyframeIcon size={12} aria-hidden />
      ) : (
        <KeyframeOutlineIcon size={12} aria-hidden />
      )}
    </button>
  );
}
