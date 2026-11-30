import { useTranslation } from "react-i18next";
import type {
  ShadowStyle,
  StrokeStyle,
  TextStyle,
  TextStylePatch_Deserialize,
} from "../../bindings";
import { tk } from "../../i18n";
import { IconButton } from "../ui/Button";
import { TrashIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Section } from "../ui/Section";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { ChipButton, ColorField, FontPicker, PaintField } from "./styleFields";

/**
 * Réglages d'un style de texte, partagés par Texte (V3) : `set` envoie le patch.
 * Police et remplissage sont essentiels ; contour, ombre, halo, fond et mise en page avancés.
 * `idPrefix` sépare la mémoire du repli (`inspector.text`).
 */
export function TextStyleFields({
  idPrefix,
  style,
  set,
}: {
  idPrefix: string;
  style: TextStyle;
  set: (patch: TextStylePatch_Deserialize, what: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Section id={`${idPrefix}.font`} title={t("text.inspector.font")}>
        <FontPicker
          value={style.font_family}
          onChange={(font_family) => set({ font_family }, t("text.inspector.font"))}
        />
        <Row label={t("text.inspector.weight")}>
          <select
            className="h-field w-full field px-2 text-sm"
            value={style.font_weight}
            onChange={(e) =>
              set({ font_weight: Number(e.target.value) }, t("text.inspector.weight"))
            }
          >
            {[100, 200, 300, 400, 500, 600, 700, 800, 900].map((w) => (
              <option key={w} value={w}>
                {tk(`text.weights.${w}`)}
              </option>
            ))}
          </select>
        </Row>
        <NumberField
          label={t("text.inspector.size")}
          value={style.font_size}
          unit="px"
          min={1}
          max={2000}
          defaultValue={96}
          onCommit={(font_size) => set({ font_size }, t("text.inspector.size"))}
        />
        <Toggle
          label={t("text.inspector.uppercase")}
          checked={style.uppercase}
          onChange={(uppercase) => set({ uppercase }, t("text.inspector.uppercase"))}
        />
        <Toggle
          label={t("text.inspector.italic")}
          checked={style.italic}
          onChange={(italic) => set({ italic }, t("text.inspector.italic"))}
        />
      </Section>

      <Section id={`${idPrefix}.fill`} title={t("text.inspector.fill")}>
        <PaintField
          paint={style.fill}
          onChange={(fill) => set({ fill }, t("text.inspector.fill"))}
        />
      </Section>

      <Section id={`${idPrefix}.stroke`} title={t("text.inspector.stroke")} level="advanced">
        <Toggle
          label={t("text.inspector.enabled")}
          checked={style.stroke.enabled}
          onChange={(enabled) =>
            set({ stroke: { ...style.stroke, enabled } }, t("text.inspector.stroke"))
          }
        />
        <ColorField
          label={t("text.inspector.color")}
          value={style.stroke.color}
          onChange={(color) =>
            set({ stroke: { ...style.stroke, color, enabled: true } }, t("text.inspector.stroke"))
          }
        />
        <NumberField
          label={t("text.inspector.width")}
          value={style.stroke.width}
          unit="px"
          min={0}
          max={100}
          defaultValue={8}
          onCommit={(width) =>
            set({ stroke: { ...style.stroke, width, enabled: true } }, t("text.inspector.stroke"))
          }
        />
        <ExtraStrokes style={style} set={set} />
      </Section>

      <Section id={`${idPrefix}.shadow`} title={t("text.inspector.shadow")} level="advanced">
        <Toggle
          label={t("text.inspector.enabled")}
          checked={style.shadow.enabled}
          onChange={(enabled) =>
            set({ shadow: { ...style.shadow, enabled } }, t("text.inspector.shadow"))
          }
        />
        <ColorField
          label={t("text.inspector.color")}
          value={style.shadow.color}
          onChange={(color) =>
            set({ shadow: { ...style.shadow, color, enabled: true } }, t("text.inspector.shadow"))
          }
        />
        <NumberField
          label={t("text.inspector.blur")}
          value={style.shadow.blur}
          unit="px"
          min={0}
          max={200}
          defaultValue={8}
          onCommit={(blur) =>
            set({ shadow: { ...style.shadow, blur, enabled: true } }, t("text.inspector.shadow"))
          }
        />
        <NumberField
          label={t("text.inspector.distance")}
          value={style.shadow.offset.y ?? 0}
          unit="px"
          min={-500}
          max={500}
          defaultValue={6}
          onCommit={(y) =>
            set(
              {
                shadow: {
                  ...style.shadow,
                  offset: { x: style.shadow.offset.x ?? 0, y },
                  enabled: true,
                },
              },
              t("text.inspector.shadow"),
            )
          }
        />
        <ExtraShadows style={style} set={set} />
      </Section>

      <Section id={`${idPrefix}.glow`} title={t("text.inspector.glow")} level="advanced">
        <Toggle
          label={t("text.inspector.enabled")}
          checked={style.glow.enabled}
          onChange={(enabled) =>
            set({ glow: { ...style.glow, enabled } }, t("text.inspector.glow"))
          }
        />
        <ColorField
          label={t("text.inspector.color")}
          value={style.glow.color}
          onChange={(color) =>
            set({ glow: { ...style.glow, color, enabled: true } }, t("text.inspector.glow"))
          }
        />
        <NumberField
          label={t("text.inspector.radius")}
          value={style.glow.radius}
          unit="px"
          min={0}
          max={200}
          defaultValue={16}
          onCommit={(radius) =>
            set({ glow: { ...style.glow, radius, enabled: true } }, t("text.inspector.glow"))
          }
        />
      </Section>

      <Section
        id={`${idPrefix}.background`}
        title={t("text.inspector.background")}
        level="advanced"
      >
        <Toggle
          label={t("text.inspector.enabled")}
          checked={style.background.enabled}
          onChange={(enabled) =>
            set({ background: { ...style.background, enabled } }, t("text.inspector.background"))
          }
        />
        <Row label={t("text.inspector.backgroundShape")}>
          <Segmented
            size="sm"
            value={style.background.shape}
            options={[
              { value: "box", label: t("text.inspector.box") },
              { value: "pill", label: t("text.inspector.pill") },
              { value: "line", label: t("text.inspector.lineBox") },
              { value: "word", label: t("text.inspector.wordBox") },
            ]}
            onChange={(shape) =>
              set(
                { background: { ...style.background, shape, enabled: true } },
                t("text.inspector.background"),
              )
            }
          />
        </Row>
        <ColorField
          label={t("text.inspector.color")}
          value={style.background.color}
          onChange={(color) =>
            set(
              { background: { ...style.background, color, enabled: true } },
              t("text.inspector.background"),
            )
          }
        />
        <NumberField
          label={t("text.inspector.padding")}
          value={style.background.padding}
          unit="px"
          min={0}
          max={500}
          defaultValue={24}
          onCommit={(padding) =>
            set(
              { background: { ...style.background, padding, enabled: true } },
              t("text.inspector.background"),
            )
          }
        />
        <NumberField
          label={t("text.inspector.cornerRadius")}
          value={style.background.corner_radius}
          unit="px"
          min={0}
          max={500}
          defaultValue={12}
          onCommit={(corner_radius) =>
            set(
              { background: { ...style.background, corner_radius, enabled: true } },
              t("text.inspector.background"),
            )
          }
        />
      </Section>

      <Section id={`${idPrefix}.layout`} title={t("text.inspector.layout")} level="advanced">
        <Row label={t("text.inspector.align")}>
          <Segmented
            size="sm"
            value={style.align}
            options={[
              { value: "left", label: t("text.inspector.left") },
              { value: "center", label: t("text.inspector.center") },
              { value: "right", label: t("text.inspector.right") },
            ]}
            onChange={(align) => set({ align }, t("text.inspector.align"))}
          />
        </Row>
        <NumberField
          label={t("text.inspector.letterSpacing")}
          value={style.letter_spacing}
          unit="px"
          min={-100}
          max={200}
          defaultValue={0}
          onCommit={(letter_spacing) => set({ letter_spacing }, t("text.inspector.letterSpacing"))}
        />
        <NumberField
          label={t("text.inspector.lineHeight")}
          value={style.line_height}
          unit="×"
          step={0.05}
          precision={2}
          min={0.3}
          max={5}
          defaultValue={1.2}
          onCommit={(line_height) => set({ line_height }, t("text.inspector.lineHeight"))}
        />
        <NumberField
          label={t("text.inspector.maxWidth")}
          value={style.max_width}
          unit="px"
          min={0}
          max={20000}
          defaultValue={0}
          onCommit={(max_width) => set({ max_width }, t("text.inspector.maxWidth"))}
        />
      </Section>
    </>
  );
}

type SetStyle = (patch: TextStylePatch_Deserialize, what: string) => void;

/** Plus de 8 couches n'apporte rien (même borne qu'en Rust, `MAX_EXTRA_LAYERS`). */
const MAX_EXTRA = 8;

/**
 * Contours supplémentaires (0.3) : chacun entoure les précédents (sa largeur s'ajoute dehors).
 * Une ligne par contour : couleur, largeur, retrait.
 */
function ExtraStrokes({ style, set }: { style: TextStyle; set: SetStyle }) {
  const { t } = useTranslation();
  const list = style.extra_strokes ?? [];
  const what = t("text.inspector.extraStrokes");
  const put = (next: StrokeStyle[]) => set({ extra_strokes: next }, what);
  return (
    <div className="flex flex-col gap-0.5 pt-1">
      {list.map((stroke, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: les couches n'ont pas d'id, leur rang les désigne
        <div key={i} className="flex items-center gap-1">
          <div className="min-w-0 flex-1">
            <ColorField
              label={t("text.inspector.layerN", { n: i + 2 })}
              value={stroke.color}
              onChange={(color) => put(list.map((s, j) => (j === i ? { ...s, color } : s)))}
            />
            <NumberField
              label={t("text.inspector.width")}
              value={stroke.width}
              unit="px"
              min={0}
              max={100}
              defaultValue={8}
              onCommit={(width) => put(list.map((s, j) => (j === i ? { ...s, width } : s)))}
            />
          </div>
          <IconButton
            icon={TrashIcon}
            size="sm"
            label={t("text.inspector.removeLayer")}
            onClick={() => put(list.filter((_, j) => j !== i))}
          />
        </div>
      ))}
      {list.length < MAX_EXTRA && (
        <div className="flex justify-end">
          <ChipButton
            onClick={() =>
              put([...list, { enabled: true, color: "#FFFFFF", width: style.stroke.width || 8 }])
            }
          >
            {t("text.inspector.addStroke")}
          </ChipButton>
        </div>
      )}
    </div>
  );
}

/** Ombres supplémentaires (0.3), sous l'ombre principale : couleur, flou, décalage. */
function ExtraShadows({ style, set }: { style: TextStyle; set: SetStyle }) {
  const { t } = useTranslation();
  const list = style.extra_shadows ?? [];
  const what = t("text.inspector.extraShadows");
  const put = (next: ShadowStyle[]) => set({ extra_shadows: next }, what);
  return (
    <div className="flex flex-col gap-0.5 pt-1">
      {list.map((shadow, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: les couches n'ont pas d'id, leur rang les désigne
        <div key={i} className="flex items-center gap-1">
          <div className="min-w-0 flex-1">
            <ColorField
              label={t("text.inspector.layerN", { n: i + 2 })}
              value={shadow.color}
              onChange={(color) => put(list.map((s, j) => (j === i ? { ...s, color } : s)))}
            />
            <NumberField
              label={t("text.inspector.blur")}
              value={shadow.blur}
              unit="px"
              min={0}
              max={200}
              defaultValue={0}
              onCommit={(blur) => put(list.map((s, j) => (j === i ? { ...s, blur } : s)))}
            />
            <NumberField
              label={t("text.inspector.distance")}
              value={shadow.offset.y ?? 0}
              unit="px"
              min={-500}
              max={500}
              defaultValue={12}
              onCommit={(y) =>
                put(list.map((s, j) => (j === i ? { ...s, offset: { x: y, y } } : s)))
              }
            />
          </div>
          <IconButton
            icon={TrashIcon}
            size="sm"
            label={t("text.inspector.removeLayer")}
            onClick={() => put(list.filter((_, j) => j !== i))}
          />
        </div>
      ))}
      {list.length < MAX_EXTRA && (
        <div className="flex justify-end">
          <ChipButton
            onClick={() =>
              put([
                ...list,
                { enabled: true, color: "#000000FF", offset: { x: 12, y: 12 }, blur: 0 },
              ])
            }
          >
            {t("text.inspector.addShadow")}
          </ChipButton>
        </div>
      )}
    </div>
  );
}
