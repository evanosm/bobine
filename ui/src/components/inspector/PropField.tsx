import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Animatable,
  type Clip,
  type ClipValues,
  type Command_Deserialize,
  commands,
  type PropPath,
  type Sequence,
  type Track,
  type Vec2,
} from "../../bindings";
import { animOf, isGroupProp, SHAPE_PROPS } from "../../project/animation";
import { paramAt } from "../../project/behaviors";
import { run } from "../../project/dispatch";
import { newKeyEasing } from "../../project/easings";
import { clearAnimation } from "../../project/keyframes";
import { numberAt, vecAt } from "../../project/motion";
import { seekTo } from "../../project/playhead";
import { isBehaviorProp, isEffectProp, isMaskProp, isTextAnimatorProp } from "../../project/props";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { agentRefAttr } from "../ai/pick/picker";
import { ChevronLeftIcon, ChevronRightIcon, KeyframeIcon, KeyframeOutlineIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../ui/Menu";
import { NumberField } from "../ui/NumberField";
import { usePropLook } from "../ui/propLook";
import { sharedValue } from "./mixedValues";

/**
 * Champ d'une propriété animable de l'Inspector (knowledge/04) : la valeur à la tête de lecture
 * (calculée par Rust, `get_clip_values`, jamais réinterpolée ici), un losange pour poser ou
 * retirer un keyframe, et les flèches vers le précédent et le suivant.
 */
export type Selected = { clip: Clip; track: Track };

/** Ce dont les champs de propriétés d'une section ont besoin : valeurs, instant, cadence. */
export type PropContext = {
  values: Map<string, ClipValues>;
  seconds: number;
  fps: { num: number; den: number };
};

/** Valeurs à la tête de lecture de chaque clip sélectionné (calculées par Rust). */
export function useClipValues(
  selected: Selected[],
  seconds: number,
  sequence: Sequence | null,
): Map<string, ClipValues> {
  const [values, setValues] = useState<Map<string, ClipValues>>(new Map());
  const key = selected.map((s) => `${s.clip.id}:${JSON.stringify(s.clip.props)}`).join("|");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la sélection et ses propriétés
  useEffect(() => {
    let cancelled = false;
    const time = secondsToFlicks(sequence ? snapToFrame(seconds, sequence.fps) : seconds);
    void Promise.all(
      selected.map((s) =>
        commands.getClipValues(s.clip.id, time).then((v) => [s.clip.id, v] as const),
      ),
    ).then((list) => {
      if (cancelled) return;
      const map = new Map<string, ClipValues>();
      for (const [id, v] of list) if (v) map.set(id, v);
      setValues(map);
    });
    return () => {
      cancelled = true;
    };
  }, [key, seconds, sequence?.fps]);
  return values;
}

function animatable(
  clip: Clip,
  prop: PropPath,
): Animatable<number | null> | Animatable<Vec2> | null {
  return animOf(clip, prop);
}

function readValue(values: ClipValues, prop: PropPath, axis?: "x" | "y"): number {
  if (isTextAnimatorProp(prop)) {
    const { animator, param } = prop.text_animator;
    const key = param === "position" ? `position.${axis ?? "x"}` : param;
    return values.text_animators[animator]?.[key] ?? 0;
  }
  if (isEffectProp(prop)) return values.effects[prop.effect.effect]?.[prop.effect.param] ?? 0;
  if (prop === "text_path_offset") return values.text_path_offset ?? 0;
  switch (prop) {
    case "volume_db":
      return values.volume_db ?? 0;
    case "opacity":
      return values.opacity ?? 1;
    case "scale":
      return values.scale ?? 1;
    case "rotation":
      return values.rotation ?? 0;
    case "position":
      return (axis === "y" ? values.position.y : values.position.x) ?? 0;
    case "anchor":
      return (axis === "y" ? values.anchor.y : values.anchor.x) ?? 0;
    case "scale_xy":
      return (axis === "y" ? values.scale_xy.y : values.scale_xy.x) ?? 1;
    case "text_reveal":
      return values.text_reveal ?? 1;
  }
  return 0;
}

/**
 * Formes et comportements (0.6) : `get_clip_values` ne donne pas leurs valeurs ; elles sont
 * évaluées ici avec la même interpolation que le rendu (`numberAt`, `vecAt`).
 */
function isLocalProp(prop: PropPath): boolean {
  return (
    isBehaviorProp(prop) ||
    isMaskProp(prop) ||
    isGroupProp(prop) ||
    (typeof prop === "string" && SHAPE_PROPS.includes(prop))
  );
}

function localValue(clip: Clip, prop: PropPath, axis: "x" | "y" | undefined, local: number) {
  const anim = animOf(clip, prop);
  if (prop === "shape_size") {
    return anim ? vecAt(anim as Animatable<Vec2>, local)[axis ?? "x"] : 0;
  }
  if (anim) return numberAt(anim as Animatable<number | null>, local);
  if (isBehaviorProp(prop)) {
    const behavior = (clip.props.behaviors ?? []).find((b) => b.id === prop.behavior.behavior);
    return behavior ? paramAt(behavior, prop.behavior.param, local) : 0;
  }
  // Masque (0.6) sans ce réglage dans le JSON : sa valeur par défaut (opacité 1, sinon 0).
  if (isMaskProp(prop)) return prop.mask.param === "opacity" ? 1 : 0;
  return 0;
}

export type PropFieldProps = {
  prop: PropPath;
  axis?: "x" | "y";
  label: string;
  unit: string;
  targets: Selected[];
  values: Map<string, ClipValues>;
  /** Facteur d'affichage (opacité 0-1 affichée 0-100 %). */
  scale?: number;
  step?: number;
  precision?: number;
  min?: number | undefined;
  max?: number | undefined;
  defaultValue: number;
  seconds: number;
  fps: { num: number; den: number };
  keyframes: boolean;
  /** Grille du cadre : champ court (voir `NumberField`), sans flèches vers les keyframes voisines. */
  compact?: boolean;
};

export function PropField({
  prop,
  axis,
  label,
  unit,
  targets,
  values,
  scale = 1,
  step = 1,
  precision = 0,
  min,
  max,
  defaultValue,
  seconds,
  fps,
  keyframes,
  compact = false,
}: PropFieldProps) {
  const { t } = useTranslation();
  const propLook = usePropLook();
  // Valeur validée en attente des valeurs recalculées par Rust : le champ ne revient pas une
  // fraction de seconde à l'ancienne valeur après un glisser (pas de saut).
  const [pending, setPending] = useState<number | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: de nouvelles valeurs remplacent l'attente
  useEffect(() => setPending(null), [values]);
  /** Instant relatif au clip, borné à sa durée, aligné sur une frame. */
  const localTime = (clip: Clip) => {
    const at = secondsToFlicks(snapToFrame(seconds, fps));
    return Math.min(Math.max(0, at - clip.timeline_start), clip.duration);
  };
  /** Valeur (non mise à l'échelle) d'un clip sur un axe, `null` tant que Rust n'a rien donné. */
  const current = (clip: Clip, ax: "x" | "y" | undefined): number | null => {
    if (isLocalProp(prop)) return localValue(clip, prop, ax, localTime(clip));
    const v = values.get(clip.id);
    return v ? readValue(v, prop, ax) : null;
  };
  const shown = targets.map((s) => {
    const v = current(s.clip, axis);
    return v == null ? null : v * scale;
  });
  const shared = sharedValue(shown);
  const value = pending ?? shared.value;
  const mixed = shared.mixed;
  const first = targets[0];
  const anim = first ? animatable(first.clip, prop) : null;
  const animated = anim?.type === "keyframed";
  const keyTimes = anim?.type === "keyframed" ? anim.value.map((k) => k.time) : [];
  const halfFrame = secondsToFlicks(fps.den / fps.num / 2);
  const keyHere = first
    ? keyTimes.find((k) => Math.abs(k - localTime(first.clip)) <= halfFrame)
    : undefined;

  const valueFor = (clip: Clip, display: number) => {
    const raw = display / scale;
    // Décalage d'un animateur de texte (0.3) : un Vec2, l'autre axe garde sa valeur.
    if (isTextAnimatorProp(prop) && prop.text_animator.param === "position") {
      const current = values.get(clip.id)?.text_animators[prop.text_animator.animator];
      const base = { x: current?.["position.x"] ?? 0, y: current?.["position.y"] ?? 0 };
      return axis === "y" ? { x: base.x, y: raw } : { x: raw, y: base.y };
    }
    // Taille d'une forme (0.6) : un Vec2 évalué ici, l'autre axe garde sa valeur.
    if (prop === "shape_size") {
      const base = { x: current(clip, "x") ?? 0, y: current(clip, "y") ?? 0 };
      return axis === "y" ? { x: base.x, y: raw } : { x: raw, y: base.y };
    }
    if (prop === "position" || prop === "anchor" || prop === "scale_xy") {
      const current = values.get(clip.id);
      const vec =
        prop === "position"
          ? current?.position
          : prop === "anchor"
            ? current?.anchor
            : current?.scale_xy;
      const neutral = prop === "scale_xy" ? 1 : 0;
      const base = { x: vec?.x ?? neutral, y: vec?.y ?? neutral };
      return axis === "y" ? { x: base.x, y: raw } : { x: raw, y: base.y };
    }
    return raw;
  };

  const commandsFor = (display: number): Command_Deserialize[] =>
    targets.map(({ clip }) => {
      const a = animatable(clip, prop);
      // Propriété animée : la modifier pose (ou remplace) un keyframe à la tête de lecture.
      if (a?.type === "keyframed") {
        const time = localTime(clip);
        const replaced = a.value.some((k) => Math.abs(k.time - time) <= halfFrame);
        return {
          type: "SetKeyframe",
          clip: clip.id,
          prop,
          time,
          value: valueFor(clip, display),
          // Un keyframe remplacé garde sa courbe ; un neuf prend celle des Réglages.
          easing: replaced ? null : newKeyEasing(prop),
        };
      }
      return { type: "SetClipProp", clip: clip.id, prop, value: valueFor(clip, display) };
    });
  const commit = (display: number) => {
    setPending(display);
    void run("history.setProp", commandsFor(display), { prop: label }).then((ok) => {
      if (!ok) setPending(null);
    });
  };
  // Glissement sur le libellé : le viewer suit en direct, sans étape d'historique (panels-4).
  const preview = (display: number | null) =>
    void commands.showInViewer(
      display == null ? null : { label: "", origin: "user", commands: commandsFor(display) },
    );

  const toggleKey = () => {
    if (!first) return;
    if (keyHere !== undefined) {
      void run("history.removeKeyframe", [
        { type: "RemoveKeyframe", clip: first.clip.id, prop, time: keyHere },
      ]);
    } else {
      const now = current(first.clip, axis);
      if (now == null) return;
      void run("history.addKeyframe", [
        {
          type: "SetKeyframe",
          clip: first.clip.id,
          prop,
          time: localTime(first.clip),
          value: valueFor(first.clip, now * scale),
          easing: newKeyEasing(prop),
        },
      ]);
    }
  };

  const jump = (direction: -1 | 1) => {
    if (!first) return;
    const now = localTime(first.clip);
    const target =
      direction > 0
        ? keyTimes.find((k) => k > now + halfFrame)
        : [...keyTimes].reverse().find((k) => k < now - halfFrame);
    if (target !== undefined) seekTo(flicksToSeconds(first.clip.timeline_start + target));
  };

  const navigable = keyframes && animated && axis !== "y";
  const jumpButton = (direction: -1 | 1) => {
    const name = direction < 0 ? t("inspector.previousKeyframe") : t("inspector.nextKeyframe");
    return (
      <button
        type="button"
        aria-label={name}
        title={name}
        onClick={() => jump(direction)}
        className={`flex h-field items-center justify-center text-fg-muted hover:text-fg ${propLook ? "w-4" : "w-6"}`}
      >
        {direction < 0 ? (
          <ChevronLeftIcon size={12} aria-hidden />
        ) : (
          <ChevronRightIcon size={12} aria-hidden />
        )}
      </button>
    );
  };

  const diamond =
    keyframes && prop !== "anchor" && axis !== "y" ? (
      <button
        type="button"
        aria-label={
          keyHere !== undefined ? t("inspector.removeKeyframe") : t("inspector.addKeyframe")
        }
        title={keyHere !== undefined ? t("inspector.removeKeyframe") : t("inspector.addKeyframe")}
        aria-pressed={keyHere !== undefined}
        onClick={toggleKey}
        className={`relative flex h-4 w-4 items-center justify-center after:absolute after:-inset-1.5 ${keyHere !== undefined ? "text-accent" : animated ? "text-fg" : "text-fg-subtle hover:text-fg"}`}
      >
        {keyHere !== undefined ? (
          // Petit rebond quand la keyframe apparaît : le geste a bien été pris en compte.
          <span key="set" className="check-pop flex">
            <KeyframeIcon size={12} aria-hidden />
          </span>
        ) : (
          <KeyframeOutlineIcon size={12} aria-hidden />
        )}
      </button>
    ) : null;

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: clic droit en raccourci ; le même choix est au clavier dans le menu Réinitialiser
    <div
      className="relative flex items-center"
      title={animated ? t("inspector.animatedLabel") : undefined}
      onContextMenu={(e) => {
        if (!animated || !first) return;
        e.preventDefault();
        setMenuOpen(true);
      }}
      // Pointable en mode sélection de l'agent (V2) : « l'échelle de ce clip ».
      {...(first ? agentRefAttr({ kind: "property", clip: first.clip.id, prop }) : {})}
    >
      {animated && first && (
        <Menu open={menuOpen} onOpenChange={setMenuOpen}>
          <MenuTrigger asChild>
            <span aria-hidden className="pointer-events-none absolute top-6 left-6 h-0 w-0" />
          </MenuTrigger>
          <MenuContent>
            <MenuItem
              onSelect={() => void clearAnimation(first.clip.id, prop, localTime(first.clip))}
            >
              {t("inspector.clearAnimation")}
            </MenuItem>
          </MenuContent>
        </Menu>
      )}
      <div className="min-w-0 flex-1">
        <NumberField
          label={label}
          value={value == null ? null : Number(value.toFixed(precision))}
          unit={unit}
          defaultValue={defaultValue}
          onCommit={commit}
          onPreview={preview}
          step={step}
          precision={precision}
          min={min}
          max={max}
          keyframe={
            propLook && navigable ? (
              // Ligne `.prop` : les flèches vers les keyframes voisines encadrent le losange.
              <span className="flex items-center">
                {jumpButton(-1)}
                {diamond}
                {jumpButton(1)}
              </span>
            ) : (
              diamond
            )
          }
          compact={compact}
          mixed={mixed}
          animated={animated}
          resetChoices={
            animated && first
              ? [
                  { label: t("inspector.resetValue"), onSelect: () => commit(defaultValue) },
                  {
                    label: t("inspector.clearAnimation"),
                    onSelect: () => void clearAnimation(first.clip.id, prop, localTime(first.clip)),
                  },
                ]
              : undefined
          }
        />
      </div>
      {!propLook && navigable && !compact && (
        <span className="flex">
          {jumpButton(-1)}
          {jumpButton(1)}
        </span>
      )}
    </div>
  );
}
