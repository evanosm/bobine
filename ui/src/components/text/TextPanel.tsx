import type { CSSProperties, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Sequence } from "../../bindings";
import { tk } from "../../i18n";
import { GROUP_PRESETS } from "../../project/groupPresets";
import {
  defaultShape,
  geometryPath,
  SHAPE_KINDS,
  type ShapeKind,
  svgPath,
} from "../../project/shapes";
import { TITLE_PRESETS } from "../../project/textAnimators";
import { TITLE_TEMPLATES, type TitleTemplate, templateStyle } from "../../project/textPresets";
import { useSequence } from "../../project/useProject";
import type { GraphicItem } from "../../state/graphicDrag";
import { AnimatedTitleTile } from "../inspector/TextAnimationSection";
import { Button } from "../ui/Button";
import { PlusIcon, TextIcon } from "../ui/icons";
import { GraphicDragGhost, useGraphicDrag } from "./graphicDrag";
import { addGroupPreset, addShape, addText, importFonts } from "./textActions";

/**
 * Panneau Texte (V3), ouvert depuis la colonne d'icônes : poser un texte ou un modèle de titre
 * à la tête de lecture. Tout passe par `dispatch` (annulable,
 * et l'agent peut faire pareil avec `AddTextClip`).
 */
export function TextPanel() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const disabled = !sequence;
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
      <GraphicDragGhost />
      <section className="flex flex-col gap-2">
        <Button variant="primary" icon={PlusIcon} disabled={disabled} onClick={() => addText()}>
          {t("text.add")}
        </Button>
        <h3 className="pt-1 text-2xs font-semibold text-fg-muted">{t("text.templates.heading")}</h3>
        <div className="grid grid-cols-2 gap-1.5">
          {TITLE_TEMPLATES.map((template) => (
            <GraphicTile
              key={template}
              item={{ type: "text", template }}
              disabled={disabled}
              onClick={() => addText(template)}
              className="flex h-14 flex-col items-start justify-center gap-0.5 rounded-md border border-border bg-surface-raised px-2.5 text-left hover:border-border-strong"
            >
              {sequence ? (
                <TemplateSample template={template} sequence={sequence} />
              ) : (
                <TextIcon size={14} aria-hidden className="text-fg-muted" />
              )}
              <span className="text-2xs text-fg-muted">{tk(`text.templates.${template}`)}</span>
            </GraphicTile>
          ))}
        </div>
      </section>

      {/* Formes (0.6) : un clic pose la forme à la tête de lecture, un glissé où on la lâche.
          Géométrie, couleurs, contour et tracé progressif se règlent ensuite dans l'Inspector. */}
      <section className="flex flex-col gap-2">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("shape.heading")}</h3>
        <div className="grid grid-cols-4 gap-1.5">
          {SHAPE_KINDS.map((kind) => (
            <GraphicTile
              key={kind}
              item={{ type: "shape", kind }}
              disabled={disabled}
              onClick={() => void addShape(kind)}
              title={tk(`shape.kinds.${kind}`)}
              className="flex aspect-square items-center justify-center rounded-md border border-border bg-surface-raised text-accent hover:border-border-strong"
            >
              <ShapeGlyph kind={kind} />
            </GraphicTile>
          ))}
        </div>
      </section>

      {/* Groupes (0.6-G) : textes rangés par un autolayout, avec un fond qui suit le texte. */}
      <section className="flex flex-col gap-2">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("group.presets.heading")}</h3>
        <div className="grid grid-cols-2 gap-1.5">
          {GROUP_PRESETS.map((preset) => (
            <button
              key={preset}
              type="button"
              disabled={disabled}
              onClick={() => void addGroupPreset(preset)}
              className="flex h-10 items-center rounded-md border border-border bg-surface-raised px-2.5 text-left text-2xs text-fg-muted hover:border-border-strong disabled:opacity-50"
            >
              {tk(`group.presets.${preset}`)}
            </button>
          ))}
        </div>
      </section>

      {/* Titres animés (US-8.3) : aperçu au survol, un clic pose le titre animé à la tête de
          lecture. L'animation se règle ensuite dans l'Inspector, comme tout texte. */}
      {sequence && (
        <section className="flex flex-col gap-2">
          <h3 className="text-2xs font-semibold text-fg-muted">
            {t("textAnimators.presets.title")}
          </h3>
          <div className="grid grid-cols-2 gap-1.5">
            {TITLE_PRESETS.map((preset) => (
              <AnimatedTitleTile
                key={preset}
                preset={preset}
                text={t("text.templates.titleSample")}
                style={null}
                onApply={() => addText("title", undefined, preset)}
              />
            ))}
          </div>
        </section>
      )}

      <section className="flex flex-col gap-2">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("text.fonts.heading")}</h3>
        <Button variant="secondary" disabled={disabled} onClick={() => void importFonts()}>
          {t("text.fonts.import")}
        </Button>
      </section>
    </div>
  );
}

/** Vignette cliquable (pose à la tête de lecture) et glissable (pose où on lâche). */
function GraphicTile({
  item,
  disabled,
  onClick,
  title,
  className,
  children,
}: {
  item: GraphicItem;
  disabled: boolean;
  onClick: () => void;
  title?: string;
  className: string;
  children: ReactNode;
}) {
  const onPointerDown = useGraphicDrag(item, onClick, disabled);
  return (
    <button
      type="button"
      disabled={disabled}
      title={title}
      aria-label={title}
      onPointerDown={onPointerDown}
      // Le clic au clavier (Entrée, Espace) ne passe pas par le pointeur.
      onKeyDown={(e) => {
        if (e.key === "Enter" && !disabled) {
          e.preventDefault();
          onClick();
        }
      }}
      className={`press touch-none disabled:opacity-40 ${className}`}
    >
      {children}
    </button>
  );
}

/**
 * Aperçu d'un modèle de titre dans sa police, son poids et son alignement (audit panels-19) :
 * on voit la différence entre les modèles avant d'en poser un.
 */
function TemplateSample({ template, sequence }: { template: TitleTemplate; sequence: Sequence }) {
  const { style } = templateStyle(template, sequence);
  const boxed = style.background?.enabled === true;
  const css: CSSProperties = {
    fontFamily: `"${style.font_family ?? "Inter"}", sans-serif`,
    fontWeight: style.font_weight ?? 600,
    textTransform: style.uppercase ? "uppercase" : "none",
    // Le bandeau du modèle (bas de titre), dans sa couleur.
    backgroundColor: boxed ? (style.background?.color ?? undefined) : undefined,
  };
  return (
    <span
      style={css}
      className={`max-w-full truncate text-sm leading-tight ${
        boxed ? "rounded-sm px-1 text-accent-fg" : "text-fg"
      } ${style.align === "left" ? "self-start" : "self-center"}`}
    >
      {tk(`text.templates.${template}Sample`)}
    </span>
  );
}

/** Dessin d'une forme de base, le même tracé que le moteur (`geometryPath`). */
function ShapeGlyph({ kind }: { kind: ShapeKind }) {
  const shape = defaultShape(kind, { width: 100, height: 100 });
  const d = svgPath(geometryPath(shape.geometry, 0));
  return (
    <svg viewBox="-16 -16 32 32" className="size-7" aria-hidden>
      <path d={d} fill="currentColor" transform="scale(1.1)" />
    </svg>
  );
}
