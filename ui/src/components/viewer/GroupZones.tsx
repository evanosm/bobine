import { type PointerEvent as ReactPointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Command_Deserialize, PropPath } from "../../bindings";
import { commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { run } from "../../project/dispatch";
import type { GroupClip } from "../../project/groups";
import { numberAt } from "../../project/motion";
import { layoutPaddingProp } from "../../project/props";
import type { Layer } from "../ai/pick/viewerPick";
import { draggedValue, groupZones, oppositeSide, type Zone } from "./layoutZones";

type Drag = {
  zone: Zone;
  start: number;
  startX: number;
  startY: number;
  value: number;
  both: boolean;
  x: number;
  y: number;
};

/**
 * Zones d'écart et de marges d'un groupe rangé sélectionné (0.6-G, comme Figma) : teintées, plus
 * fort au survol ; glisser règle la valeur (Alt : les deux marges opposées), affichée pendant le
 * geste. Le viewer suit le geste sans l'appliquer (`show_in_viewer`), UNE transaction au relâchement.
 */
export function GroupZones({
  group,
  layer,
  items,
  local,
  toScreen,
}: {
  group: GroupClip;
  layer: Layer;
  /** Enfants rangés, dans l'ordre de la mise en page. */
  items: Layer[];
  /** Temps local du groupe (flicks). */
  local: number;
  toScreen: number;
}) {
  const { t } = useTranslation();
  const [drag, setDrag] = useState<Drag | null>(null);
  const frame = useRef(0);
  const layout = group.source.layout;
  if (!layout || Math.abs(layer.box.rotation) > 0.01) return null;
  const row = layout.direction === "row";
  const p = layout.padding;
  const padding = {
    top: p ? numberAt(p.top, local) : 0,
    right: p ? numberAt(p.right, local) : 0,
    bottom: p ? numberAt(p.bottom, local) : 0,
    left: p ? numberAt(p.left, local) : 0,
  };
  const gap = layout.auto_gap ? null : numberAt(layout.gap ?? { type: "static", value: 0 }, local);
  const zones = groupZones(
    layer.rect,
    padding,
    items.map((c) => c.rect),
    row,
    toScreen,
  ).filter((z) => z.kind === "padding" || gap !== null);

  const animated = (prop: PropPath) => {
    if (prop === "layout_gap") return layout.gap?.type === "keyframed";
    if (typeof prop === "object" && "layout_padding" in prop)
      return p?.[prop.layout_padding.side]?.type === "keyframed";
    return false;
  };
  const set = (prop: PropPath, value: number): Command_Deserialize =>
    animated(prop)
      ? { type: "SetKeyframe", clip: group.id, prop, time: local, value, easing: null }
      : { type: "SetClipProp", clip: group.id, prop, value };
  const commandsFor = (d: Drag): Command_Deserialize[] => {
    if (d.zone.kind === "gap") return [set("layout_gap", d.value)];
    const sides = d.both ? [d.zone.side, oppositeSide(d.zone.side)] : [d.zone.side];
    return sides.map((side) => set(layoutPaddingProp(side), d.value));
  };

  const down = (zone: Zone, e: ReactPointerEvent) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const start = zone.kind === "gap" ? (gap ?? 0) : padding[zone.side];
    setDrag({
      zone,
      start,
      startX: e.clientX,
      startY: e.clientY,
      value: start,
      both: e.altKey,
      x: e.clientX,
      y: e.clientY,
    });
  };
  const move = (e: ReactPointerEvent) => {
    if (!drag) return;
    const value = draggedValue(
      drag.zone,
      drag.start,
      e.clientX - drag.startX,
      e.clientY - drag.startY,
      row,
      toScreen,
    );
    const next = { ...drag, value, both: e.altKey, x: e.clientX, y: e.clientY };
    setDrag(next);
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({ label: "", origin: "user", commands: commandsFor(next) })
        .catch(reportIpcError);
    });
  };
  const up = () => {
    cancelAnimationFrame(frame.current);
    const d = drag;
    setDrag(null);
    if (!d) return;
    if (d.value !== d.start) void run("history.editGroup", commandsFor(d));
    else void commands.showInViewer(null).catch(reportIpcError);
  };

  return (
    <>
      {zones.map((zone) => {
        const active = drag?.zone === zone || (drag && sameZone(drag.zone, zone));
        const label =
          zone.kind === "gap" ? t("group.gap") : t(`group.padding.${zone.side}` as const);
        return (
          <div
            key={zone.kind === "gap" ? `gap-${zone.rect.x}-${zone.rect.y}` : zone.side}
            role="presentation"
            title={label}
            onPointerDown={(e) => down(zone, e)}
            onPointerMove={move}
            onPointerUp={up}
            onPointerCancel={up}
            className={`pointer-events-auto absolute bg-accent/25 opacity-60 transition-opacity duration-(--dur-fast) hover:opacity-100 ${active ? "opacity-100" : ""}`}
            style={{
              left: zone.rect.x,
              top: zone.rect.y,
              width: zone.rect.width,
              height: zone.rect.height,
              cursor:
                zone.kind === "gap"
                  ? row
                    ? "ew-resize"
                    : "ns-resize"
                  : zone.side === "left" || zone.side === "right"
                    ? "ew-resize"
                    : "ns-resize",
            }}
          />
        );
      })}
      {drag && (
        <span
          className="pointer-events-none fixed z-10 rounded-xs bg-accent px-1.5 py-0.5 text-2xs font-semibold text-accent-fg tabular-nums"
          style={{ left: drag.x + 12, top: drag.y + 12 }}
        >
          {drag.value}
        </span>
      )}
    </>
  );
}

function sameZone(a: Zone, b: Zone): boolean {
  if (a.kind === "gap" || b.kind === "gap") {
    return a.kind === b.kind && a.rect.x === b.rect.x && a.rect.y === b.rect.y;
  }
  return a.side === b.side;
}
