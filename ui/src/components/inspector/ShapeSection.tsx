import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { LineCap, LineJoin, ShapePaint, ShapeSource } from "../../bindings";
import { run } from "../../project/dispatch";
import {
  gradientAngle,
  makePaint,
  type PaintKind,
  paintColor,
  paintEndColor,
  SHAPE_ACCENT,
  setShapeCommand,
  shapeBounds,
  shapeOf,
} from "../../project/shapes";
import { secondsToFlicks } from "../../time";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { type PropContext, PropField, type Selected } from "./PropField";
import { ColorField } from "./styleFields";

/**
 * Forme (0.6) : géométrie, remplissage, contour et tracé progressif d'UN clip forme. Les
 * valeurs animables passent par `PropField` (losanges de keyframes comme ailleurs) ; le reste
 * (nombre de côtés, couleurs, joints) remplace la forme par `SetShape`, en une étape.
 */
export function ShapeSection({ target, context }: { target: Selected; context: PropContext }) {
  const { t } = useTranslation();
  const shape = shapeOf(target.clip);
  if (!shape) return null;
  const local = Math.max(0, secondsToFlicks(context.seconds) - target.clip.timeline_start);
  const size = shapeBounds(shape, local);
  const g = shape.geometry;
  const update = (next: ShapeSource) =>
    void run("history.editShape", [setShapeCommand(target.clip.id, next)]);
  const field = (
    prop: Parameters<typeof PropField>[0]["prop"],
    label: string,
    unit: string,
    defaultValue: number,
    extra: Partial<Parameters<typeof PropField>[0]> = {},
  ) => (
    <PropField
      {...context}
      targets={[target]}
      prop={prop}
      label={label}
      unit={unit}
      defaultValue={defaultValue}
      min={0}
      keyframes
      compact
      {...extra}
    />
  );

  return (
    <div className="flex flex-col pb-2">
      <div className="grid grid-cols-2 gap-x-2">
        {(g.kind === "rectangle" || g.kind === "ellipse") && (
          <>
            {field("shape_size", t("shape.width"), "px", 200, { axis: "x" })}
            {field("shape_size", t("shape.height"), "px", 200, { axis: "y" })}
          </>
        )}
        {g.kind === "rectangle" && field("corner_radius", t("shape.cornerRadius"), "px", 0)}
        {(g.kind === "polygon" || g.kind === "star") && (
          <>
            <NumberField
              label={g.kind === "star" ? t("shape.points") : t("shape.sides")}
              value={g.kind === "star" ? g.points : g.sides}
              unit=""
              min={3}
              max={64}
              step={1}
              defaultValue={g.kind === "star" ? 5 : 6}
              compact
              onCommit={(n) => {
                const count = Math.min(64, Math.max(3, Math.round(n)));
                update({
                  ...shape,
                  geometry: g.kind === "star" ? { ...g, points: count } : { ...g, sides: count },
                });
              }}
            />
            {field("shape_radius", t("shape.radius"), "px", 100)}
          </>
        )}
        {g.kind === "star" && field("inner_radius", t("shape.innerRadius"), "px", 40)}
      </div>

      <FillFields shape={shape} size={size} onChange={update} />
      <StrokeFields shape={shape} size={size} onChange={update}>
        {field("stroke_width", t("shape.strokeWidth"), "px", 4, { max: 2000 })}
      </StrokeFields>

      <h4 className="pt-3 pb-1 text-2xs font-semibold text-fg-muted">{t("shape.trim")}</h4>
      <div className="grid grid-cols-2 gap-x-2">
        {field("trim_start", t("shape.trimStart"), "%", 0, { scale: 100, max: 100 })}
        {field("trim_end", t("shape.trimEnd"), "%", 100, { scale: 100, max: 100 })}
        {field("trim_offset", t("shape.trimOffset"), "°", 0, {
          scale: 360,
          min: -36000,
          max: 36000,
        })}
      </div>
    </div>
  );
}

/** Aplat, dégradé linéaire ou radial, ou rien. */
function FillFields({
  shape,
  size,
  onChange,
}: {
  shape: ShapeSource;
  size: { width: number; height: number };
  onChange: (shape: ShapeSource) => void;
}) {
  const { t } = useTranslation();
  const fill = shape.fill ?? null;
  return (
    <>
      <Toggle
        label={t("shape.fill")}
        checked={fill !== null}
        onChange={(on) =>
          onChange({ ...shape, fill: on ? { type: "solid", color: SHAPE_ACCENT } : null })
        }
      />
      {fill && (
        <PaintFields paint={fill} size={size} onChange={(p) => onChange({ ...shape, fill: p })} />
      )}
    </>
  );
}

function PaintFields({
  paint,
  size,
  onChange,
}: {
  paint: ShapePaint;
  size: { width: number; height: number };
  onChange: (paint: ShapePaint) => void;
}) {
  const { t } = useTranslation();
  const from = paintColor(paint);
  const to = paintEndColor(paint);
  const angle = gradientAngle(paint);
  const remake = (kind: PaintKind, a: string, b: string, deg = angle) =>
    onChange(makePaint(kind, a, b, size, deg));
  return (
    <div className="flex flex-col pl-4.5">
      <div className="py-1.5">
        <Segmented
          size="sm"
          value={paint.type}
          options={[
            { value: "solid", label: t("shape.solid") },
            { value: "linear_gradient", label: t("shape.linear") },
            { value: "radial_gradient", label: t("shape.radial") },
          ]}
          onChange={(kind) => remake(kind, from, to)}
        />
      </div>
      <ColorField
        label={paint.type === "solid" ? t("shape.color") : t("shape.from")}
        value={from}
        onChange={(hex) => remake(paint.type, hex, to)}
      />
      {paint.type !== "solid" && (
        <ColorField
          label={t("shape.to")}
          value={to}
          onChange={(hex) => remake(paint.type, from, hex)}
        />
      )}
      {paint.type === "linear_gradient" && (
        <NumberField
          label={t("shape.angle")}
          value={angle}
          unit="°"
          min={-360}
          max={360}
          defaultValue={90}
          onCommit={(deg) => remake(paint.type, from, to, deg)}
        />
      )}
    </div>
  );
}

/** Contour : couleur, épaisseur (animable), joints et bouts. */
function StrokeFields({
  shape,
  size,
  onChange,
  children,
}: {
  shape: ShapeSource;
  size: { width: number; height: number };
  onChange: (shape: ShapeSource) => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const stroke = shape.stroke ?? null;
  return (
    <>
      <Toggle
        label={t("shape.stroke")}
        checked={stroke !== null}
        onChange={(on) =>
          onChange({
            ...shape,
            stroke: on
              ? {
                  paint: { type: "solid", color: "#FFFFFF" },
                  width: { type: "static", value: 4 },
                  join: "round",
                  cap: "round",
                }
              : null,
          })
        }
      />
      {stroke && (
        <div className="flex flex-col pl-4.5">
          <PaintFields
            paint={stroke.paint}
            size={size}
            onChange={(paint) => onChange({ ...shape, stroke: { ...stroke, paint } })}
          />
          {children}
          <Row label={t("shape.join")}>
            <Segmented<LineJoin>
              size="sm"
              value={stroke.join ?? "miter"}
              options={[
                { value: "miter", label: t("shape.joins.miter") },
                { value: "round", label: t("shape.joins.round") },
                { value: "bevel", label: t("shape.joins.bevel") },
              ]}
              onChange={(join) => onChange({ ...shape, stroke: { ...stroke, join } })}
            />
          </Row>
          <Row label={t("shape.cap")}>
            <Segmented<LineCap>
              size="sm"
              value={stroke.cap ?? "butt"}
              options={[
                { value: "butt", label: t("shape.caps.butt") },
                { value: "round", label: t("shape.caps.round") },
                { value: "square", label: t("shape.caps.square") },
              ]}
              onChange={(cap) => onChange({ ...shape, stroke: { ...stroke, cap } })}
            />
          </Row>
        </div>
      )}
    </>
  );
}
