import {
  type Clip,
  type ClipEffect,
  type Command_Deserialize,
  commands,
  type EffectInfo,
  type EffectKind,
  type Sequence,
} from "../bindings";
import { createStore, newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { run } from "./dispatch";

/**
 * Effets d'un clip (0.5, lot E2), côté UI : le catalogue (lu une fois dans Rust, jamais
 * recopié), les vignettes du panneau Effets et les commandes qu'elles envoient. Tout passe par
 * `AddEffect` / `PunchIn` (annulables, et Bob fait pareil). Depuis FX-0, le zoom d'impact est un
 * effet de la pile comme les autres : aucun effet ne touche au cadre du clip.
 */

/** Une vignette du panneau Effets : un effet de la pile et son préréglage (`null` = celui du geste). */
export type EffectTile = { id: string; kind: EffectKind; preset: string | null };

/** Les effets, dans l'ordre du panneau. */
export const EFFECT_TILES: EffectTile[] = [
  { id: "punch_in", kind: "punch_in", preset: null },
  { id: "shake", kind: "shake", preset: null },
  { id: "transform", kind: "transform", preset: null },
  { id: "flash", kind: "flash", preset: null },
  { id: "gaussian_blur", kind: "gaussian_blur", preset: null },
  { id: "directional_blur", kind: "directional_blur", preset: null },
  { id: "radial_blur", kind: "radial_blur", preset: null },
  { id: "sharpen", kind: "sharpen", preset: null },
  { id: "glow", kind: "glow", preset: null },
  { id: "chromatic_aberration", kind: "chromatic_aberration", preset: null },
  { id: "grain", kind: "grain", preset: null },
  { id: "glitch", kind: "glitch", preset: null },
  { id: "vignette", kind: "vignette", preset: null },
  { id: "color", kind: "color", preset: null },
  { id: "curves", kind: "curves", preset: null },
  { id: "lut", kind: "lut", preset: null },
  { id: "chroma_key", kind: "chroma_key", preset: null },
  { id: "drop_shadow", kind: "drop_shadow", preset: null },
  { id: "mosaic", kind: "mosaic", preset: null },
  { id: "corner_pin", kind: "corner_pin", preset: null },
];

/** Les looks des filtres (`LOOKS` côté Rust), dans l'ordre du panneau. */
export const LOOKS = [
  "warm",
  "cool",
  "mono",
  "faded",
  "cinema",
  "vintage",
  "vivid",
  "night",
] as const;

export const LOOK_TILES: EffectTile[] = LOOKS.map((look) => ({
  id: `filter:${look}`,
  kind: "filter" as EffectKind,
  preset: look,
}));

/** Catégories du panneau Effets (hotfix 2026-11-29, demande de l'utilisateur), dans l'ordre affiché. */
export const EFFECT_CATEGORIES = [
  "motion",
  "blur",
  "color",
  "looks",
  "light",
  "stylize",
  "keying",
] as const;
export type EffectCategory = (typeof EFFECT_CATEGORIES)[number];

/** Catégorie de chaque effet ; un effet absent tombe dans « Stylisation » (jamais caché). */
export const CATEGORY_OF: Partial<Record<EffectKind, EffectCategory>> = {
  punch_in: "motion",
  shake: "motion",
  transform: "motion",
  corner_pin: "motion",
  gaussian_blur: "blur",
  directional_blur: "blur",
  radial_blur: "blur",
  sharpen: "blur",
  color: "color",
  curves: "color",
  lut: "color",
  filter: "looks",
  glow: "light",
  flash: "light",
  vignette: "light",
  grain: "light",
  chromatic_aberration: "stylize",
  glitch: "stylize",
  mosaic: "stylize",
  drop_shadow: "stylize",
  chroma_key: "keying",
};

/** Effets et filtres rangés par catégorie, dans l'ordre du panneau ; une catégorie vide est omise. */
export function effectGroups(): { category: EffectCategory; tiles: EffectTile[] }[] {
  const all = [...EFFECT_TILES, ...LOOK_TILES];
  return EFFECT_CATEGORIES.map((category) => ({
    category,
    tiles: all.filter((tile) => (CATEGORY_OF[tile.kind] ?? "stylize") === category),
  })).filter((group) => group.tiles.length > 0);
}

/** Catalogue (paramètres, bornes, préréglages), chargé au premier besoin. */
export const effectCatalogStore = createStore<EffectInfo[]>([]);
let loading: Promise<void> | null = null;

export function loadEffectCatalog(): Promise<void> {
  if (!loading) {
    loading = commands
      .getEffectCatalog()
      .then((list) => effectCatalogStore.set(list))
      .catch(() => {
        loading = null;
      });
  }
  return loading;
}

export function effectInfo(kind: EffectKind): EffectInfo | undefined {
  return effectCatalogStore.get().find((info) => info.kind === kind);
}

/** Les clips qui peuvent porter un effet d'image : ceux des pistes vidéo. */
export function videoClipsOf(sequence: Sequence, ids: string[]): Clip[] {
  return sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips.filter((c) => ids.includes(c.id)));
}

/**
 * Instant du zoom d'impact dans un clip (relatif au clip) : la tête de lecture si elle est dans
 * le clip avec la place de zoomer, sinon le début du clip.
 */
export function punchInTime(clip: Clip, playheadSeconds: number, sequence: Sequence): number {
  const frame = sequence.fps.den / sequence.fps.num;
  const at = snapToFrame(playheadSeconds, sequence.fps);
  const start = clip.timeline_start;
  const local = secondsToFlicks(at) - start;
  // Six images pour monter : il faut au moins cette place avant la fin du clip.
  const room = clip.duration - secondsToFlicks(frame * 6);
  return local >= 0 && local <= room ? local : 0;
}

/** Commandes d'une vignette appliquée à des clips. `effectId` : id de l'effet posé. */
export function tileCommands(
  tile: EffectTile,
  clips: Clip[],
  sequence: Sequence,
  playheadSeconds: number,
  effectId: string = newId(),
): Command_Deserialize[] {
  if (tile.kind === "punch_in") {
    return clips.map((clip) => ({
      type: "PunchIn" as const,
      clip: clip.id,
      at: punchInTime(clip, playheadSeconds, sequence),
      amount: null,
      frames: null,
      release: null,
      effect: effectId,
    }));
  }
  // Un nul (0.5) n'a pas de pixels : il ne prend que le zoom d'impact.
  const pictures = clips.filter((c) => c.source.type !== "null");
  if (pictures.length === 0) return [];
  return [
    {
      type: "AddEffect" as const,
      clips: pictures.map((c) => c.id),
      effect: effectId,
      kind: tile.kind,
      preset: tile.preset,
      index: null,
    },
  ];
}

/** Clé de traduction du nom d'une vignette. */
export function tileLabelKey(tile: EffectTile): string {
  if (tile.kind === "filter" && tile.preset) return `effects.looks.${tile.preset}`;
  return `effects.kinds.${tile.kind}`;
}

/** Pose une vignette sur des clips (une étape d'historique). */
export function applyTile(
  tile: EffectTile,
  clips: Clip[],
  sequence: Sequence,
  playheadSeconds: number,
): Promise<boolean> {
  return run("effects.history.add", tileCommands(tile, clips, sequence, playheadSeconds));
}

/** Les effets d'un clip (champ omis du JSON quand la pile est vide). */
export function effectsOf(clip: Clip): ClipEffect[] {
  return clip.props.effects ?? [];
}

/** Valeur statique (ou première keyframe) d'un paramètre, `null` s'il manque. */
function staticValue(effect: ClipEffect, key: string): number | null {
  const anim = effect.params[key];
  if (!anim) return null;
  if (anim.type === "static") return anim.value ?? null;
  return null;
}

/**
 * Préréglage dont l'effet a exactement les valeurs (sans animation), `null` sinon : la
 * pastille allumée dans l'Inspector se déduit des valeurs, rien n'est stocké.
 */
export function matchingPreset(effect: ClipEffect, info: EffectInfo): string | null {
  for (const preset of info.presets) {
    const values = Object.entries(preset.values).every(([key, value]) => {
      const current = staticValue(effect, key);
      const expected = value ?? 0;
      return current != null && Math.abs(current - expected) < 1e-4;
    });
    const options = Object.entries(preset.options).every(
      ([key, value]) => (effect.options?.[key] ?? null) === value,
    );
    if (values && options) return preset.id;
  }
  return null;
}

/** Glisser une vignette du panneau Effets vers un clip de la timeline (événements pointer). */
export type EffectDrag = { tile: EffectTile; x: number; y: number; dropped: boolean } | null;
export const effectDragStore = createStore<EffectDrag>(null);
