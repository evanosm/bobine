import * as Popover from "@radix-ui/react-popover";
import { useTranslation } from "react-i18next";
import type { KeyframeRef, PropPath, PropValue, Sequence } from "../../bindings";
import { formatNumber } from "../../lib/format";
import { useStore } from "../../lib/store";
import {
  commonEasing,
  copySelectedEasing,
  deleteSelectedKeyframes,
  easingClipboard,
  existingRefs,
  findClip,
  keysOf,
  pasteEasing,
  reverseSelection,
  setSelectedEasing,
  useKeyframeSelection,
} from "../../project/keyframes";
import { useSequence } from "../../project/useProject";
import { IconButton } from "../ui/Button";
import { CopyIcon, PasteIcon, SwapIcon, TrashIcon } from "../ui/icons";
import { EasingPicker } from "./EasingPicker";

/** Valeur d'une propriété, telle que l'Inspector l'affiche (aperçu de l'éditeur de courbe). */
export function formatPropValue(prop: PropPath, value: PropValue): string {
  if (typeof value === "object" && value !== null) {
    return `${Math.round(value.x ?? 0)}, ${Math.round(value.y ?? 0)} px`;
  }
  const v = value ?? 0;
  switch (prop) {
    case "opacity":
    case "scale":
    case "text_reveal":
      return `${Math.round(v * 100)} %`;
    case "rotation":
      return `${formatNumber(v, 1)}°`;
    case "volume_db":
      return `${formatNumber(v, 1)} dB`;
    default:
      return String(Math.round(v));
  }
}

/**
 * Vraie valeur pendant le segment qui suit la keyframe `ref` (progression easée `p`), ou
 * `undefined` s'il n'y a pas de keyframe après elle (pas de segment).
 */
export function segmentValue(
  sequence: Sequence | null,
  ref: KeyframeRef | undefined,
): ((p: number) => string) | undefined {
  const clip = ref ? findClip(sequence, ref.clip) : undefined;
  if (!ref || !clip) return undefined;
  const keys = keysOf(clip, ref.prop);
  const index = keys.findIndex((k) => k.time === ref.time);
  const a = keys[index]?.value;
  const b = keys[index + 1]?.value;
  if (a === undefined || b === undefined) return undefined;
  return (p) => {
    if (typeof a === "object" && a !== null && typeof b === "object" && b !== null) {
      const lerp = (u: number | null, w: number | null) => (u ?? 0) + ((w ?? 0) - (u ?? 0)) * p;
      return formatPropValue(ref.prop, { x: lerp(a.x, b.x), y: lerp(a.y, b.y) });
    }
    const u = typeof a === "number" ? a : 0;
    const w = typeof b === "number" ? b : 0;
    return formatPropValue(ref.prop, u + (w - u) * p);
  };
}

/** Easing de la sélection de keyframes, et ses actions (copier, coller, inverser, supprimer). */
export function SelectedEasing({ large = false }: { large?: boolean }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const refs = existingRefs(sequence, useKeyframeSelection());
  const copied = useStore(easingClipboard);
  if (refs.length === 0) {
    return <p className="py-2 text-sm text-fg-muted">{t("easings.noSelection")}</p>;
  }
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-1">
        <p className="min-w-0 flex-1 truncate text-sm text-fg">
          {t("easings.selected", { count: refs.length })}
        </p>
        <IconButton
          size="sm"
          icon={CopyIcon}
          label={t("actions.keyframes.copyEasing")}
          onClick={copySelectedEasing}
        />
        <IconButton
          size="sm"
          icon={PasteIcon}
          label={t("actions.keyframes.pasteEasing")}
          disabled={!copied}
          onClick={pasteEasing}
        />
        <IconButton
          size="sm"
          icon={SwapIcon}
          label={t("actions.keyframes.reverse")}
          disabled={refs.length < 2}
          onClick={() => void reverseSelection()}
        />
        <IconButton
          size="sm"
          icon={TrashIcon}
          label={t("actions.keyframes.delete")}
          onClick={() => void deleteSelectedKeyframes()}
        />
      </div>
      <EasingPicker
        value={commonEasing(sequence, refs)}
        onChange={setSelectedEasing}
        valueAt={segmentValue(sequence, refs[0])}
        large={large}
      />
    </div>
  );
}

/**
 * Popover de la timeline (V5) : ouvert sur une keyframe ou sur le segment qui la suit,
 * ancré au point cliqué (`x`, `y` relatifs à la zone des clips).
 */
export function EasingPopover({
  at,
  onClose,
}: {
  at: { x: number; y: number } | null;
  onClose: () => void;
}) {
  return (
    <Popover.Root open={at != null} onOpenChange={(open) => !open && onClose()}>
      <Popover.Anchor
        className="pointer-events-none absolute h-0 w-0"
        style={{ left: at?.x ?? 0, top: at?.y ?? 0 }}
      />
      <Popover.Portal>
        <Popover.Content
          side="bottom"
          align="start"
          sideOffset={8}
          collisionPadding={8}
          className="float-in z-50 max-h-[min(36rem,var(--radix-popover-content-available-height))] w-72 overflow-y-auto rounded-md bg-surface-raised p-3 text-sm text-fg shadow-[var(--shadow-float)] outline-none"
        >
          <SelectedEasing />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
