import { useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  AutoLayout,
  Clip,
  GroupBackground,
  LayoutAlign,
  LayoutItem,
  Presence,
  SizeMode,
  Sizing,
} from "../../bindings";
import { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { TRANSITION_PRESETS } from "../../project/easings";
import { defaultLayout, isGroup } from "../../project/groups";
import { useLayoutBoxes } from "../../project/layoutBoxes";
import { numberAt } from "../../project/motion";
import { layoutPaddingProp } from "../../project/props";
import { SHAPE_ACCENT } from "../../project/shapes";
import { secondsToFlicks } from "../../time";
import { EasingThumbs } from "../keyframes/EasingThumbs";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { type PropContext, PropField, type Selected } from "./PropField";
import { ColorField } from "./styleFields";

const ALIGNS: LayoutAlign[] = ["start", "center", "end"];

/**
 * Autolayout d'UN groupe (0.6-G), compact, à la Figma : direction, alignement en grille 3 × 3,
 * écart (ou auto), marges, largeur et hauteur ; sous « Avancé », la présence et le glissement ;
 * puis le fond. Les valeurs animables (écart, marges, rayon) passent par `PropField` (losanges) ;
 * le reste remplace la mise en page par `SetAutoLayout`, en une étape.
 */
export function GroupSection({ target, context }: { target: Selected; context: PropContext }) {
  const { t } = useTranslation();
  const boxes = useLayoutBoxes();
  const [advanced, setAdvanced] = useState(false);
  const [sides, setSides] = useState(false);
  const clip = target.clip;
  if (!isGroup(clip)) return null;
  const layout = clip.source.layout ?? null;
  const box = boxes.groups.get(clip.id) ?? { width: 0, height: 0 };
  const setLayout = (next: AutoLayout | null) =>
    void run("history.editGroup", [{ type: "SetAutoLayout", group: clip.id, layout: next }]);

  const field = (
    prop: Parameters<typeof PropField>[0]["prop"],
    label: string,
    defaultValue: number,
  ) => (
    <PropField
      {...context}
      targets={[target]}
      prop={prop}
      label={label}
      unit="px"
      defaultValue={defaultValue}
      min={0}
      keyframes
      compact
    />
  );

  return (
    <div className="flex flex-col pb-2">
      <Toggle
        label={t("group.addLayout")}
        checked={layout !== null}
        onChange={(on) => setLayout(on ? defaultLayout() : null)}
      />
      {layout && (
        <>
          <div className="py-1.5">
            <Segmented
              size="sm"
              label={t("group.autoLayout")}
              value={layout.wrap ? "wrap" : layout.direction}
              options={[
                { value: "row", label: t("group.direction.row") },
                { value: "column", label: t("group.direction.column") },
                { value: "wrap", label: t("group.direction.wrap") },
              ]}
              onChange={(v) =>
                setLayout({
                  ...layout,
                  direction: v === "column" ? "column" : "row",
                  wrap: v === "wrap",
                })
              }
            />
          </div>
          <Row label={t("group.align")}>
            <AlignGrid layout={layout} onChange={setLayout} />
          </Row>
          {layout.direction === "row" && (
            <Toggle
              label={t("group.baseline")}
              checked={layout.align_cross === "baseline"}
              onChange={(on) => setLayout({ ...layout, align_cross: on ? "baseline" : "center" })}
            />
          )}
          <div className="grid grid-cols-2 items-center gap-x-2">
            {layout.auto_gap ? (
              <NumberField
                label={t("group.gap")}
                value={null}
                unit=""
                defaultValue={0}
                disabled
                compact
                onCommit={() => {}}
              />
            ) : (
              field("layout_gap", t("group.gap"), 0)
            )}
            <Toggle
              label={t("group.autoGap")}
              checked={layout.auto_gap ?? false}
              onChange={(on) => setLayout({ ...layout, auto_gap: on })}
            />
          </div>
          {sides ? (
            <div className="grid grid-cols-2 gap-x-2">
              {field(layoutPaddingProp("top"), t("group.padding.top"), 0)}
              {field(layoutPaddingProp("right"), t("group.padding.right"), 0)}
              {field(layoutPaddingProp("bottom"), t("group.padding.bottom"), 0)}
              {field(layoutPaddingProp("left"), t("group.padding.left"), 0)}
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-x-2">
              <PairField
                clip={clip}
                label={t("group.padding.horizontal")}
                sides={["left", "right"]}
                seconds={context.seconds}
              />
              <PairField
                clip={clip}
                label={t("group.padding.vertical")}
                sides={["top", "bottom"]}
                seconds={context.seconds}
              />
            </div>
          )}
          <Toggle label={t("group.padding.sides")} checked={sides} onChange={setSides} />
          <SizingRow
            label={t("group.width")}
            sizing={layout.width}
            current={box.width}
            onChange={(width) => setLayout({ ...layout, width })}
          />
          <SizingRow
            label={t("group.height")}
            sizing={layout.height}
            current={box.height}
            onChange={(height) => setLayout({ ...layout, height })}
          />
          <Toggle label={t("group.advanced")} checked={advanced} onChange={setAdvanced} />
          {advanced && (
            <div className="flex flex-col pl-4.5">
              <Toggle
                label={t("group.clip")}
                checked={layout.clip ?? false}
                onChange={(clip) => setLayout({ ...layout, clip })}
              />
              <Toggle
                label={t("group.firstOnTop")}
                checked={layout.first_on_top ?? false}
                onChange={(first_on_top) => setLayout({ ...layout, first_on_top })}
              />
              <Row label={t("group.presence")}>
                <Segmented<Presence>
                  size="sm"
                  value={layout.presence ?? "reserve"}
                  options={[
                    { value: "reserve", label: t("group.presenceNames.reserve") },
                    { value: "collapse", label: t("group.presenceNames.collapse") },
                  ]}
                  onChange={(presence) => setLayout({ ...layout, presence })}
                />
              </Row>
              {layout.presence === "collapse" && (
                <>
                  <NumberField
                    label={t("group.reflow")}
                    value={layout.reflow?.frames ?? 12}
                    unit={t("group.frames")}
                    min={0}
                    max={600}
                    step={1}
                    defaultValue={12}
                    onCommit={(n) =>
                      setLayout({
                        ...layout,
                        reflow: {
                          frames: Math.max(0, Math.round(n)),
                          easing: layout.reflow?.easing ?? { type: "ease_in_out" },
                        },
                      })
                    }
                  />
                  <div className="py-1.5">
                    <EasingThumbs
                      label={t("group.reflow")}
                      presets={TRANSITION_PRESETS}
                      value={layout.reflow?.easing ?? { type: "ease_in_out" }}
                      columns={4}
                      onPick={(easing) =>
                        setLayout({
                          ...layout,
                          reflow: { frames: layout.reflow?.frames ?? 12, easing },
                        })
                      }
                    />
                  </div>
                </>
              )}
              {layout.wrap && (
                <NumberField
                  label={t("group.lineGap")}
                  value={layout.cross_gap ?? 0}
                  unit="px"
                  min={0}
                  defaultValue={0}
                  onCommit={(cross_gap) =>
                    setLayout({ ...layout, cross_gap: Math.max(0, cross_gap) })
                  }
                />
              )}
            </div>
          )}
          <BackgroundFields clip={clip} context={context} target={target} />
        </>
      )}
    </div>
  );
}

/** Grille 3 × 3 de Figma : axe principal × axe transversal (une ligne en ligne, une colonne sinon). */
function AlignGrid({
  layout,
  onChange,
}: {
  layout: AutoLayout;
  onChange: (layout: AutoLayout) => void;
}) {
  const { t } = useTranslation();
  const row = layout.direction === "row";
  const main = layout.align_main ?? "start";
  const cross = layout.align_cross ?? "center";
  return (
    <div role="radiogroup" aria-label={t("group.align")} className="grid w-fit grid-cols-3 gap-0.5">
      {ALIGNS.flatMap((vertical) =>
        ALIGNS.map((horizontal) => {
          // En ligne, l'axe principal est horizontal ; en colonne, vertical.
          const m = row ? horizontal : vertical;
          const c = row ? vertical : horizontal;
          const on = m === main && c === cross;
          return (
            // biome-ignore lint/a11y/useSemanticElements: case de la grille d'alignement, rôle radio explicite
            <button
              key={`${vertical}-${horizontal}`}
              type="button"
              role="radio"
              aria-checked={on}
              aria-label={t("group.alignCell", {
                main: tk(`group.alignNames.${m}`),
                cross: tk(`group.alignNames.${c}`),
              })}
              className="grid size-5 place-items-center rounded-xs hover:bg-surface-hover"
              onClick={() => onChange({ ...layout, align_main: m, align_cross: c })}
            >
              <span
                className={on ? "size-2 rounded-xs bg-accent" : "size-1 rounded-full bg-fg-subtle"}
              />
            </button>
          );
        }),
      )}
    </div>
  );
}

/** Marge horizontale ou verticale : la même valeur sur deux côtés, en une étape. */
function PairField({
  clip,
  label,
  sides,
  seconds,
}: {
  clip: Clip;
  label: string;
  sides: ["left", "right"] | ["top", "bottom"];
  seconds: number;
}) {
  if (clip.source.type !== "group" || !clip.source.layout) return null;
  const padding = clip.source.layout.padding;
  const local = Math.max(0, secondsToFlicks(seconds) - clip.timeline_start);
  const values = sides.map((side) => (padding ? numberAt(padding[side], local) : 0));
  const same = values[0] === values[1];
  return (
    <NumberField
      label={label}
      value={same ? (values[0] ?? 0) : null}
      mixed={!same}
      unit="px"
      min={0}
      defaultValue={0}
      compact
      onCommit={(value) =>
        void run(
          "history.editGroup",
          sides.map((side) => ({
            type: "SetClipProp" as const,
            clip: clip.id,
            prop: layoutPaddingProp(side),
            value: Math.max(0, value),
          })),
        )
      }
    />
  );
}

/** Fixe, Contenu ou Remplir, et la valeur fixe. */
function SizingRow({
  label,
  sizing,
  current,
  onChange,
}: {
  label: string;
  sizing: Sizing | undefined;
  /** Taille actuelle : la valeur de départ quand on passe en fixe (rien ne saute). */
  current: number;
  onChange: (sizing: Sizing) => void;
}) {
  const { t } = useTranslation();
  const mode = sizing?.mode ?? "hug";
  return (
    <div className="flex flex-col gap-1 py-1">
      <span className="text-xs text-fg-muted">{label}</span>
      <div className="grid grid-cols-[1fr_auto] items-center gap-1.5">
        <Segmented<SizeMode>
          size="sm"
          value={mode}
          options={[
            { value: "fixed", label: t("group.sizing.fixed") },
            { value: "hug", label: t("group.sizing.hug") },
            { value: "fill", label: t("group.sizing.fill") },
          ]}
          onChange={(next) =>
            onChange({
              ...(sizing ?? { mode: "hug", value: 0 }),
              mode: next,
              value: next === "fixed" ? Math.round(current) : (sizing?.value ?? 0),
            })
          }
        />
        {mode === "fixed" && (
          <NumberField
            label=""
            value={sizing?.value ?? 0}
            unit="px"
            min={0}
            defaultValue={Math.round(current)}
            compact
            onCommit={(value) =>
              onChange({ ...(sizing ?? { mode: "fixed", value: 0 }), value: Math.max(0, value) })
            }
          />
        )}
      </div>
    </div>
  );
}

/** Fond du groupe : couleur, contour, rayon (animable). */
function BackgroundFields({
  clip,
  context,
  target,
}: {
  clip: Clip;
  context: PropContext;
  target: Selected;
}) {
  const { t } = useTranslation();
  if (clip.source.type !== "group") return null;
  const background = clip.source.background ?? null;
  const set = (next: GroupBackground | null) =>
    void run("history.editGroup", [
      { type: "SetGroupBackground", group: clip.id, background: next },
    ]);
  const fill = background?.fill;
  const color = fill?.type === "solid" ? fill.color : SHAPE_ACCENT;
  return (
    <>
      <Toggle
        label={t("group.background")}
        checked={background !== null}
        onChange={(on) =>
          set(
            on
              ? {
                  fill: { type: "solid", color: SHAPE_ACCENT },
                  stroke: null,
                  corner_radius: { type: "static", value: 8 },
                }
              : null,
          )
        }
      />
      {background && (
        <div className="flex flex-col pl-4.5">
          <ColorField
            label={t("shape.color")}
            value={color}
            onChange={(hex) => set({ ...background, fill: { type: "solid", color: hex } })}
          />
          <PropField
            {...context}
            targets={[target]}
            prop="group_corner_radius"
            label={t("group.radius")}
            unit="px"
            defaultValue={8}
            min={0}
            keyframes
            compact
          />
        </div>
      )}
    </>
  );
}

/**
 * Enfant d'un groupe rangé (0.6-G) : sa taille dans la mise en page (Fixe, Contenu, Remplir) et
 * « Hors autolayout ».
 */
export function LayoutItemSection({ clip }: { clip: Clip }) {
  const { t } = useTranslation();
  const item: LayoutItem = clip.props.layout_item ?? {
    order: 4_294_967_295,
    width: { mode: "hug", value: 0 },
    height: { mode: "hug", value: 0 },
    absolute: false,
  };
  const set = (next: LayoutItem) =>
    void run("history.editLayoutItem", [{ type: "SetLayoutItem", clip: clip.id, item: next }]);
  return (
    <div className="flex flex-col pb-2">
      <SizingRow
        label={t("group.width")}
        sizing={item.width}
        current={0}
        onChange={(width) => set({ ...item, width })}
      />
      <SizingRow
        label={t("group.height")}
        sizing={item.height}
        current={0}
        onChange={(height) => set({ ...item, height })}
      />
      <Toggle
        label={t("group.absolute")}
        checked={item.absolute ?? false}
        onChange={(absolute) => set({ ...item, absolute })}
      />
    </div>
  );
}
