import type { Clip, ClipEffect, Command_Deserialize, Track } from "../bindings";
import { newId } from "../lib/store";
import { trackEffectsOf } from "./effectLayers";
import { effectsOf } from "./effects";

/**
 * Qui porte une pile d'effets : un clip (0.5, calque d'effets compris) ou une piste vidéo
 * (0.6-F). La section Effets de l'Inspector est la même ; seules les commandes changent. Une pile
 * de piste a des valeurs fixes (pas de keyframes) et se fige avec la piste verrouillée.
 */
export type StackOwner = { type: "clip"; clip: Clip } | { type: "track"; track: Track };

export function stackEffects(owner: StackOwner): ClipEffect[] {
  return owner.type === "clip" ? effectsOf(owner.clip) : trackEffectsOf(owner.track);
}

/** Une pile de piste verrouillée ne change pas (Rust refuse aussi). */
export function stackFrozen(owner: StackOwner): boolean {
  return owner.type === "track" && owner.track.locked;
}

export type EffectChange = {
  params?: Record<string, number>;
  options?: Record<string, string>;
  enabled?: boolean;
  seed?: number;
};

export function setEffectCommand(
  owner: StackOwner,
  effect: string,
  change: EffectChange,
): Command_Deserialize {
  const common = {
    effect,
    params: change.params ?? {},
    options: change.options ?? {},
    enabled: change.enabled ?? null,
    seed: change.seed ?? null,
  };
  return owner.type === "clip"
    ? { type: "SetEffect", clips: [owner.clip.id], ...common }
    : { type: "SetTrackEffect", track: owner.track.id, preset: null, ...common };
}

export function moveEffectCommand(
  owner: StackOwner,
  effect: string,
  index: number,
): Command_Deserialize {
  return owner.type === "clip"
    ? { type: "MoveEffect", clip: owner.clip.id, effect, index }
    : { type: "MoveTrackEffect", track: owner.track.id, effect, index };
}

export function removeEffectCommand(owner: StackOwner, effect: string): Command_Deserialize {
  return owner.type === "clip"
    ? { type: "RemoveEffect", clips: [owner.clip.id], effect }
    : { type: "RemoveTrackEffect", track: owner.track.id, effect };
}

export function presetCommand(
  owner: StackOwner,
  effect: string,
  preset: string,
): Command_Deserialize {
  return owner.type === "clip"
    ? { type: "ApplyEffectPreset", clips: [owner.clip.id], effect, preset }
    : {
        type: "SetTrackEffect",
        track: owner.track.id,
        effect,
        preset,
        params: {},
        options: {},
        enabled: null,
        seed: null,
      };
}

/**
 * Dupliquer un effet juste sous lui. Une piste n'a pas de `DuplicateEffect` : on ajoute le même
 * effet puis on recopie ses valeurs (fixes), en une transaction.
 */
export function duplicateCommands(
  owner: StackOwner,
  effect: ClipEffect,
  newEffect: string = newId(),
): Command_Deserialize[] {
  if (owner.type === "clip") {
    return [
      { type: "DuplicateEffect", clip: owner.clip.id, effect: effect.id, new_effect: newEffect },
    ];
  }
  const index = trackEffectsOf(owner.track).findIndex((e) => e.id === effect.id);
  const params: Record<string, number> = {};
  for (const [key, anim] of Object.entries(effect.params)) {
    if (anim?.type === "static" && anim.value != null) params[key] = anim.value;
  }
  return [
    {
      type: "AddTrackEffect",
      track: owner.track.id,
      effect: newEffect,
      kind: effect.kind,
      preset: null,
      index: index + 1,
    },
    {
      type: "SetTrackEffect",
      track: owner.track.id,
      effect: newEffect,
      preset: null,
      params,
      options: { ...(effect.options ?? {}) },
      enabled: effect.enabled,
      seed: effect.seed,
    },
  ];
}

/** Fichier `.cube` d'un effet LUT (FX-3) : choisi par l'utilisateur, jamais par un agent. */
export function lutFileCommand(
  owner: StackOwner,
  effect: string,
  path: string,
): Command_Deserialize {
  return owner.type === "clip"
    ? { type: "SetEffectLut", clip: owner.clip.id, track: null, effect, path }
    : { type: "SetEffectLut", clip: null, track: owner.track.id, effect, path };
}
