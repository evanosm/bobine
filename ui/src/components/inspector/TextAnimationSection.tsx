import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type AnimatorUnit,
  type Clip,
  type Command_Deserialize,
  commands,
  type PropPath,
  type RangeUnits,
  type SelectorOrder,
  type SelectorShape,
  type TextAnimator,
  type TextStyle,
} from "../../bindings";
import { tk } from "../../i18n";
import { animOf } from "../../project/animation";
import { run } from "../../project/dispatch";
import { TEXT_ANIMATOR_PRESETS } from "../../project/easings";
import { decodeBase64 } from "../../project/mediaAssets";
import { textAnimatorProp } from "../../project/props";
import {
  ANIMATOR_UNITS,
  animatorsOf,
  moveAnimator,
  newAnimator,
  nextAnimatorId,
  PATH_PRESETS,
  patchAnimator,
  presetAnimators,
  presetCommand,
  presetPath,
  SELECTOR_ORDERS,
  SELECTOR_SHAPES,
  setAnimators,
  setPath,
  TITLE_PRESETS,
  type TitlePreset,
  textPathOf,
} from "../../project/textAnimators";
import { useSequence } from "../../project/useProject";
import { frameMs, frameToFlicks, loopFrameCount, secondsToFlicks, snapToFrame } from "../../time";
import { EasingThumbs } from "../keyframes/EasingThumbs";
import { IconButton } from "../ui/Button";
import { ChevronDownIcon, PlusIcon, TrashIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";
import { Section } from "../ui/Section";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { type PropContext, PropField, type Selected } from "./PropField";
import { ChipButton, ColorField } from "./styleFields";

/**
 * Texte animé (0.3) dans la section Texte de l'Inspector : préréglages de titres (avec aperçu
 * dessiné par le moteur du lecteur), pile d'animateurs par lettre, mot ou ligne, texte sur un
 * tracé. Simple par défaut (unité, plage, décalage, opacité, mouvement) ; forme de la sélection,
 * ordre, easing, couleur et interlettrage dans « Plus de réglages ». Chaque geste = UNE commande.
 */
export function TextAnimationSection({
  target,
  context,
}: {
  target: Selected;
  context: PropContext;
}) {
  const { t } = useTranslation();
  const clip = target.clip;
  if (clip.source.type !== "text") return null;
  const animators = animatorsOf(clip);
  const commit = (list: TextAnimator[], label: string) =>
    void run("history.textAnimators", [setAnimators(clip.id, list)], { name: label });
  const add = () =>
    commit([...animators, newAnimator(nextAnimatorId(animators))], t("textAnimators.add"));

  return (
    <>
      <Section id="inspector.text.titles" title={t("textAnimators.presets.title")}>
        <TitlePresets clip={clip} />
      </Section>

      <Section
        id="inspector.text.animators"
        title={t("textAnimators.title")}
        actions={
          <IconButton icon={PlusIcon} size="sm" label={t("textAnimators.add")} onClick={add} />
        }
      >
        <div className="flex flex-col gap-2">
          {animators.length === 0 && (
            <p className="text-2xs text-fg-muted">{t("textAnimators.empty")}</p>
          )}
          {animators.map((animator, index) => (
            <AnimatorCard
              key={animator.id}
              target={target}
              context={context}
              animator={animator}
              index={index}
              list={animators}
              commit={commit}
            />
          ))}
        </div>
      </Section>

      <Section id="inspector.text.path" title={t("textAnimators.path.title")} level="advanced">
        <TextPathFields target={target} context={context} />
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------------------
// Préréglages de titres animés, avec aperçu
// ---------------------------------------------------------------------------------------

function TitlePresets({ clip }: { clip: Clip }) {
  const { t } = useTranslation();
  return (
    <div className="grid grid-cols-2 gap-1.5">
      {TITLE_PRESETS.map((preset) => (
        <AnimatedTitleTile
          key={preset}
          preset={preset}
          text={sampleText(clip)}
          style={clip.source.type === "text" ? clip.source.style : null}
          onApply={(label) => {
            const command = presetCommand(clip, preset);
            if (command) void run("history.textAnimators", [command], { name: label });
          }}
        />
      ))}
      <ChipButton
        onClick={() =>
          void run("history.textAnimators", [setAnimators(clip.id, [])], {
            name: t("textAnimators.presets.none"),
          })
        }
      >
        {t("textAnimators.presets.none")}
      </ChipButton>
    </div>
  );
}

/** Texte court de l'aperçu : le début du titre (le style du clip, à petite taille). */
function sampleText(clip: Clip): string {
  const text = clip.source.type === "text" ? clip.source.text.trim() : "";
  const words = text.split(/\s+/).slice(0, 2).join(" ");
  return words.length > 0 ? words.slice(0, 14) : tk("textAnimators.presets.sample");
}

/**
 * Aperçu d'un titre animé : une image par image de séquence (instants espacés de 1/fps, joués
 * à 1/fps), `PREVIEW_SECONDS` visées. Plafond de 96 images rendues (1,6 s à 60 i/s ; le moteur plafonne aussi à 96) :
 * la durée visée est exacte jusqu'à 60 i/s.
 */
const PREVIEW_MAX_FRAMES = 96;
const DEFAULT_FPS = { num: 30, den: 1 };
const PREVIEW_SECONDS = 1.6;

/**
 * Vignette d'un titre animé : l'image posée au repos, l'animation au survol. Sert à l'Inspector
 * (style du texte choisi) et à la bibliothèque (`style` nul : style par défaut d'un texte).
 */
export function AnimatedTitleTile({
  preset,
  text,
  style,
  onApply,
}: {
  preset: TitlePreset;
  text: string;
  style: TextStyle | null;
  onApply: (label: string) => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [frames, setFrames] = useState<ImageBitmap[] | null>(null);
  const [playing, setPlaying] = useState(false);
  const loading = useRef(false);
  const fps = useSequence()?.fps ?? DEFAULT_FPS;

  const load = () => {
    if (loading.current || frames) return;
    loading.current = true;
    const count = loopFrameCount(fps, PREVIEW_SECONDS, PREVIEW_MAX_FRAMES);
    // Le moteur répartit `count` images de 0 à `duration` : pas de 1/fps exactement.
    const duration = frameToFlicks(Math.max(1, count - 1), fps);
    void commands
      .previewTextAnimation(
        text,
        style,
        presetAnimators(preset, style?.font_size ?? 96, duration),
        duration,
        count,
        48,
      )
      .then((list) =>
        Promise.all(
          list.map((f) =>
            createImageBitmap(new ImageData(decodeBase64(f.rgba_base64), f.width, f.height)),
          ),
        ),
      )
      .then(setFrames)
      .catch(() => setFrames([]));
  };

  // L'image posée se calcule dès que la vignette est visible (sinon la galerie reste noire
  // jusqu'au survol) ; une seule fois par vignette, et seulement pour celles qu'on voit.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `load` se protège par `loading`
  useEffect(() => {
    const element = canvas.current;
    if (!element || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        load();
        observer.disconnect();
      }
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Image affichée : la dernière (titre posé) au repos, l'animation au survol (sauf mouvement
  // réduit : l'image posée seulement).
  useEffect(() => {
    const element = canvas.current;
    const ctx = element?.getContext("2d");
    if (!element || !ctx || !frames || frames.length === 0) return;
    const draw = (frame: ImageBitmap) => {
      const ratio = Math.min(element.width / frame.width, element.height / frame.height, 1);
      const w = frame.width * ratio;
      const h = frame.height * ratio;
      ctx.clearRect(0, 0, element.width, element.height);
      ctx.drawImage(frame, (element.width - w) / 2, (element.height - h) / 2, w, h);
    };
    const last = frames[frames.length - 1];
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (!playing || reduced) {
      if (last) draw(last);
      return;
    }
    let index = 0;
    const step = frameMs(fps);
    const timer = window.setInterval(() => {
      const frame = frames[index % (frames.length + 4)] ?? last;
      if (frame) draw(frame);
      index += 1;
    }, step);
    return () => window.clearInterval(timer);
  }, [frames, playing, fps]);

  const label = tk(`textAnimators.presets.${preset}`);
  return (
    <button
      type="button"
      onPointerEnter={() => {
        load();
        setPlaying(true);
      }}
      onPointerLeave={() => setPlaying(false)}
      onFocus={() => {
        load();
        setPlaying(true);
      }}
      onBlur={() => setPlaying(false)}
      onClick={() => onApply(label)}
      className="flex flex-col items-stretch gap-1 rounded-md border border-border bg-surface-raised p-1 text-left text-2xs text-fg hover:border-border-strong"
    >
      <canvas
        ref={canvas}
        width={160}
        height={48}
        aria-hidden
        className="h-8 w-full rounded-sm bg-viewer"
      />
      <span className="truncate px-0.5">{label}</span>
    </button>
  );
}

// ---------------------------------------------------------------------------------------
// Un animateur
// ---------------------------------------------------------------------------------------

/** Commande qui change une propriété à la tête de lecture (keyframe si elle est animée). */
function propCommand(
  clip: Clip,
  prop: PropPath,
  value: number,
  context: PropContext,
): Command_Deserialize {
  const at = secondsToFlicks(snapToFrame(context.seconds, context.fps));
  const time = Math.min(Math.max(0, at - clip.timeline_start), clip.duration);
  if (animOf(clip, prop)?.type === "keyframed") {
    return { type: "SetKeyframe", clip: clip.id, prop, time, value, easing: null };
  }
  return { type: "SetClipProp", clip: clip.id, prop, value };
}

function AnimatorCard({
  target,
  context,
  animator,
  index,
  list,
  commit,
}: {
  target: Selected;
  context: PropContext;
  animator: TextAnimator;
  index: number;
  list: TextAnimator[];
  commit: (list: TextAnimator[], label: string) => void;
}) {
  const { t } = useTranslation();
  const clip = target.clip;
  const name = animator.name || t("textAnimators.defaultName", { n: index + 1 });
  const enabled = animator.enabled ?? true;
  const patch = (p: Partial<TextAnimator>, label: string) =>
    commit(patchAnimator(list, animator.id, p), label);
  const percent = (animator.range_units ?? "percent") === "percent";

  const field = (
    param: string,
    options: {
      unit: string;
      scale?: number;
      min?: number;
      max?: number;
      fallback: number;
      axis?: "x" | "y";
      label?: string;
    },
  ) => (
    <PropField
      key={`${param}${options.axis ?? ""}`}
      prop={textAnimatorProp(animator.id, param)}
      {...(options.axis ? { axis: options.axis } : {})}
      label={options.label ?? tk(`textAnimators.params.${param}`)}
      targets={[target]}
      values={context.values}
      unit={options.unit}
      scale={options.scale ?? 1}
      precision={0}
      min={options.min}
      max={options.max}
      defaultValue={options.fallback}
      seconds={context.seconds}
      fps={context.fps}
      keyframes
    />
  );

  return (
    <section
      className={`rounded-md border border-border bg-surface p-2 ${enabled ? "" : "opacity-60"}`}
      aria-label={name}
    >
      <header className="flex items-center gap-1">
        <input
          type="checkbox"
          className="slider-thin"
          aria-label={t("textAnimators.enabled")}
          checked={enabled}
          onChange={(e) => patch({ enabled: e.target.checked }, t("textAnimators.enabled"))}
        />
        <input
          key={animator.name}
          aria-label={t("textAnimators.name")}
          defaultValue={name}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
          onBlur={(e) => {
            const next = e.currentTarget.value.trim();
            if (next && next !== name) patch({ name: next }, t("textAnimators.name"));
          }}
          className="h-6 min-w-0 flex-1 truncate rounded-sm bg-transparent px-1 text-sm font-medium text-fg hover:bg-hover focus:bg-surface-raised focus:outline-none"
        />
        <IconButton
          icon={ChevronDownIcon}
          size="sm"
          label={t("textAnimators.moveUp")}
          className="rotate-180"
          disabled={index === 0}
          onClick={() =>
            commit(moveAnimator(list, animator.id, index - 1), t("textAnimators.moveUp"))
          }
        />
        <IconButton
          icon={ChevronDownIcon}
          size="sm"
          label={t("textAnimators.moveDown")}
          disabled={index === list.length - 1}
          onClick={() =>
            commit(moveAnimator(list, animator.id, index + 1), t("textAnimators.moveDown"))
          }
        />
        <IconButton
          icon={TrashIcon}
          size="sm"
          label={t("textAnimators.remove")}
          onClick={() =>
            commit(
              list.filter((a) => a.id !== animator.id),
              t("textAnimators.remove"),
            )
          }
        />
      </header>

      <div className="mt-1.5 flex flex-col gap-0.5 pl-1">
        <Segmented<AnimatorUnit>
          size="sm"
          label={t("textAnimators.unit")}
          value={animator.unit ?? "letter"}
          onChange={(unit) => patch({ unit }, t("textAnimators.unit"))}
          options={ANIMATOR_UNITS.map((u) => ({ value: u, label: tk(`textAnimators.units.${u}`) }))}
        />
        {percent && <RangeBar clip={clip} animator={animator} context={context} />}
      </div>
      {field("offset", { unit: percent ? "%" : "", fallback: 0, min: -1000, max: 1000 })}
      {field("opacity", { unit: "%", scale: 100, min: 0, max: 100, fallback: 100 })}
      {field("position", {
        unit: "px",
        axis: "x",
        fallback: 0,
        label: t("textAnimators.params.x"),
      })}
      {field("position", {
        unit: "px",
        axis: "y",
        fallback: 0,
        label: t("textAnimators.params.y"),
      })}
      {field("scale", { unit: "%", scale: 100, min: 0, max: 2000, fallback: 100 })}
      {field("rotation", { unit: "°", fallback: 0 })}
      {field("blur", { unit: "px", min: 0, max: 200, fallback: 0 })}

      <Section id="inspector.text.animator.more" title={t("textAnimators.more")} level="advanced">
        <Row label={t("textAnimators.shape")} className="pl-1">
          <select
            className="h-7 w-full field px-1.5 text-sm"
            value={animator.shape ?? "square"}
            onChange={(e) =>
              patch({ shape: e.target.value as SelectorShape }, t("textAnimators.shape"))
            }
          >
            {SELECTOR_SHAPES.map((s) => (
              <option key={s} value={s}>
                {tk(`textAnimators.shapes.${s}`)}
              </option>
            ))}
          </select>
        </Row>
        <Row label={t("textAnimators.order")} className="pl-1">
          <select
            className="h-7 w-full field px-1.5 text-sm"
            value={animator.order ?? "normal"}
            onChange={(e) =>
              patch({ order: e.target.value as SelectorOrder }, t("textAnimators.order"))
            }
          >
            {SELECTOR_ORDERS.map((o) => (
              <option key={o} value={o}>
                {tk(`textAnimators.orders.${o}`)}
              </option>
            ))}
          </select>
        </Row>
        {animator.order === "random" && (
          <NumberField
            label={t("textAnimators.seed")}
            unit=""
            value={animator.seed ?? 0}
            min={0}
            max={9999}
            defaultValue={0}
            onCommit={(seed) => patch({ seed: Math.round(seed) }, t("textAnimators.seed"))}
          />
        )}
        <div className="flex flex-col gap-1.5 pt-1.5 pb-1 pl-1">
          <p className="text-sm text-fg-muted">{t("textAnimators.easing")}</p>
          <EasingThumbs
            label={t("textAnimators.easing")}
            presets={TEXT_ANIMATOR_PRESETS}
            value={animator.easing ?? { type: "linear" }}
            onPick={(easing) => patch({ easing }, t("textAnimators.easing"))}
            columns={3}
          />
        </div>
        <Row label={t("textAnimators.rangeUnits")} className="pl-1">
          <Segmented<RangeUnits>
            size="sm"
            value={animator.range_units ?? "percent"}
            onChange={(range_units) => patch({ range_units }, t("textAnimators.rangeUnits"))}
            options={[
              { value: "percent", label: t("textAnimators.percent") },
              { value: "index", label: t("textAnimators.index") },
            ]}
          />
        </Row>
        {field("start", { unit: percent ? "%" : "", fallback: 0 })}
        {field("end", { unit: percent ? "%" : "", fallback: 100 })}
        {field("amount", { unit: "%", scale: 100, min: 0, max: 100, fallback: 100 })}
        {field("tracking", { unit: "px", min: -1000, max: 1000, fallback: 0 })}
        <div className="pl-1">
          <Toggle
            label={t("textAnimators.fill")}
            checked={animator.fill != null}
            onChange={(on) => patch({ fill: on ? "#FF3355" : null }, t("textAnimators.fill"))}
          />
        </div>
        {animator.fill != null && (
          <ColorField
            label={t("textAnimators.fillColor")}
            value={animator.fill}
            onChange={(fill) => patch({ fill }, t("textAnimators.fill"))}
          />
        )}
      </Section>
    </section>
  );
}

/**
 * Plage d'un animateur en % : la zone choisie (décalage compris, à la tête de lecture) sur une
 * piste, et deux poignées (début, fin) qu'on glisse. Le relâchement envoie la commande.
 */
function RangeBar({
  clip,
  animator,
  context,
}: {
  clip: Clip;
  animator: TextAnimator;
  context: PropContext;
}) {
  const { t } = useTranslation();
  const track = useRef<HTMLDivElement>(null);
  const values = context.values.get(clip.id)?.text_animators[animator.id];
  const start = values?.start ?? 0;
  const end = values?.end ?? 100;
  const offset = values?.offset ?? 0;
  const [drag, setDrag] = useState<{ which: "start" | "end"; value: number } | null>(null);
  const shownStart = drag?.which === "start" ? drag.value : start;
  const shownEnd = drag?.which === "end" ? drag.value : end;
  const lo = Math.max(0, Math.min(100, Math.min(shownStart, shownEnd) + offset));
  const hi = Math.max(0, Math.min(100, Math.max(shownStart, shownEnd) + offset));

  const valueAt = (clientX: number) => {
    const rect = track.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return 0;
    const raw = ((clientX - rect.left) / rect.width) * 100 - offset;
    return Math.round(Math.max(-100, Math.min(200, raw)));
  };
  const handle = (which: "start" | "end", value: number) => {
    const left = Math.max(0, Math.min(100, value + offset));
    return (
      <span
        role="slider"
        tabIndex={0}
        aria-label={t(`textAnimators.params.${which}`)}
        aria-valuemin={-100}
        aria-valuemax={200}
        aria-valuenow={Math.round(value)}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          setDrag({ which, value });
        }}
        onPointerMove={(e) => {
          if (drag?.which === which) setDrag({ which, value: valueAt(e.clientX) });
        }}
        onPointerUp={() => {
          if (drag?.which !== which) return;
          const prop = textAnimatorProp(animator.id, which);
          void run("history.setProp", [propCommand(clip, prop, drag.value, context)], {
            prop: t(`textAnimators.params.${which}`),
          });
          setDrag(null);
        }}
        onKeyDown={(e) => {
          const delta = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
          if (delta === 0) return;
          e.preventDefault();
          const prop = textAnimatorProp(animator.id, which);
          const step = e.shiftKey ? 10 : 1;
          void run("history.setProp", [propCommand(clip, prop, value + delta * step, context)], {
            prop: t(`textAnimators.params.${which}`),
          });
        }}
        className="absolute top-1/2 h-3.5 w-1.5 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize rounded-sm bg-fg shadow-sm focus-visible:outline-2 focus-visible:outline-accent"
        style={{ left: `${left}%` }}
      />
    );
  };

  return (
    <div className="flex h-6 items-center">
      <div ref={track} className="relative h-1.5 w-full rounded-full bg-surface-raised">
        <span
          aria-hidden
          className="absolute inset-y-0 rounded-full bg-accent-subtle"
          style={{ left: `${lo}%`, width: `${hi - lo}%` }}
        />
        {handle("start", shownStart)}
        {handle("end", shownEnd)}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------
// Texte sur un tracé
// ---------------------------------------------------------------------------------------

function TextPathFields({ target, context }: { target: Selected; context: PropContext }) {
  const { t } = useTranslation();
  const clip = target.clip;
  const path = textPathOf(clip);
  const style = clip.source.type === "text" ? clip.source.style : null;
  // Largeur de départ : environ 0,6 em par lettre (le tracé reste réglable ensuite).
  const width = style
    ? Math.max(
        400,
        (clip.source.type === "text" ? clip.source.text.length : 8) * (style.font_size ?? 96) * 0.6,
      )
    : 800;
  return (
    <>
      <div className="grid grid-cols-2 gap-1">
        {PATH_PRESETS.map((preset) => (
          <ChipButton
            key={preset}
            onClick={() =>
              void run("history.textPath", [setPath(clip.id, presetPath(preset, width))], {
                name: tk(`textAnimators.path.presets.${preset}`),
              })
            }
          >
            {tk(`textAnimators.path.presets.${preset}`)}
          </ChipButton>
        ))}
        {path && (
          <ChipButton
            onClick={() =>
              void run("history.textPath", [setPath(clip.id, null)], {
                name: t("textAnimators.path.none"),
              })
            }
          >
            {t("textAnimators.path.none")}
          </ChipButton>
        )}
      </div>
      {path && (
        <PropField
          prop="text_path_offset"
          label={t("textAnimators.path.offset")}
          targets={[target]}
          values={context.values}
          unit="px"
          precision={0}
          defaultValue={0}
          seconds={context.seconds}
          fps={context.fps}
          keyframes
        />
      )}
    </>
  );
}
