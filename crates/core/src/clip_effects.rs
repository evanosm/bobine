//! Effets d'un clip (0.5, lot E2) : la pile d'effets, son catalogue et son évaluation.
//!
//! Repris du tag `avant-refresh` (`effects.rs` de V6) et ramené aux effets du lot E2. Un effet
//! n'est que des DONNÉES : un type (`EffectKind`), des paramètres numériques animables, deux
//! options texte au plus (couleur, look). Le dessin est fait par `editor-render` ; ici : le
//! catalogue (bornes, préréglages), la validation d'un projet reçu, l'évaluation à un instant
//! (ce que le viewer ET l'export appliquent) et le tremblement, calcul pur à graine.
//!
//! Ajouter un effet = une entrée dans `CATALOG`, son évaluation dans `image_effect` (ou
//! `shake_at` pour un mouvement) et son shader : rien à toucher dans `apply.rs`.
//!
//! Déterminisme : tout aléatoire vient de `ClipEffect.seed` et du temps du clip.

use crate::ids::EffectId;
use crate::model::Animatable;
use crate::time::{FLICKS_PER_SECOND, Flicks, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Effects allowed on one clip (a received project with more is refused).
pub const MAX_EFFECTS_PER_CLIP: usize = 16;
/// Longest effect id accepted.
const MAX_EFFECT_ID_LEN: usize = 64;

/// What an effect does. Distances are in sequence pixels. Every parameter can be animated
/// with keyframes: `prop: {effect: {effect: "<id>", param: "<key>"}}`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
    Type,
)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    /// Camera shake: `amplitude` (px), `frequency` (Hz), `rotation` (degrees), `zoom` (extra
    /// scale in %, hides the moving edges), `decay` (seconds until it stops, 0 = never),
    /// `motion_blur` (0 to 1, blur along the movement). Presets: `handheld`, `impact`, `earthquake`.
    Shake,
    /// Flash at the start of the clip: `strength` (0 to 1), `frames` (length, the flash fades
    /// out frame by frame), `offset` (frames after the clip start). Option `color` ("#RRGGBB").
    /// Presets: `white`, `soft`, `black`.
    Flash,
    /// Gaussian blur: `radius` (px). Option `edge`: `extend` (the picture edges stay solid) or
    /// `transparent` (they fade out). Presets: `light`, `medium`, `strong`.
    GaussianBlur,
    /// Darkened edges: `amount` (0 to 1), `radius` (0 to 1.5), `softness` (0 to 1), `roundness`
    /// (0 follows the frame, 1 circle). Presets: `subtle`, `cinema`, `tunnel`.
    Vignette,
    /// Basic color correction in linear light: `exposure` (stops), `contrast`, `saturation`,
    /// `temperature`, `tint`, `highlights`, `shadows`, `vibrance` (all -1 to 1, 0 = unchanged).
    /// Presets: `auto_soft`, `punchy`, `bright`, `neutral`.
    Color,
    /// Look (filter): option `look` (see `LOOKS`), `amount` (0 to 1). Presets: one per look.
    Filter,
    /// Corner pin (perspective): the image is warped so its four corners move by `tl_x`/`tl_y`
    /// (top left), `tr_x`/`tr_y` (top right), `br_x`/`br_y` (bottom right), `bl_x`/`bl_y` (bottom
    /// left). Offsets are in pixels of the SOURCE, before the clip transform (-16384 to 16384,
    /// 0 = unchanged). Outside the warped image it is transparent; a non-convex or flat
    /// quadrilateral draws nothing. Preset: `none`.
    CornerPin,
    /// Punch-in (impact zoom), added ON TOP of the clip frame (its scale and keyframes are never
    /// touched): `amount` (% of zoom at the peak), `frames` (frames to reach the peak), `release`
    /// (frames to come back, 0 = stays zoomed), `offset` (frames after the clip start), `repeat`
    /// (frames between two punches, 0 = once), `center_x`/`center_y` (zoom center, sequence
    /// pixels from the clip anchor point, its center by default). Option `curve`: `smooth` or `sharp`. Presets: `light`,
    /// `strong`, `beat`.
    PunchIn,
    /// Extra transform ON TOP of the clip frame (the clip position, scale, rotation, opacity and
    /// their keyframes are never touched): `position_x`/`position_y` (px), `scale` (%),
    /// `rotation` (degrees), `opacity` (0 to 1), `anchor_x`/`anchor_y` (pivot of the scale and
    /// rotation, px from the clip anchor point), `motion_blur` (0 to 1, seen when animated). Preset: `none`.
    Transform,
    /// Directional blur: `angle` (degrees, 0 = horizontal), `length` (px). Presets: `horizontal`,
    /// `vertical`.
    DirectionalBlur,
    /// Radial blur: `amount` (%; zoom: share of the distance to the center, spin: 100 % = 90°),
    /// `center_x`/`center_y` (px from the clip center). Option `mode`: `zoom` or `spin`. Presets:
    /// `zoom`, `swirl`.
    RadialBlur,
    /// Sharpen (unsharp mask): `amount` (%), `radius` (px). Presets: `light`, `crisp`.
    Sharpen,
    /// Glow: `threshold` (0 to 1, brightness that starts to glow), `radius` (px), `strength`
    /// (%). Option `color` ("#RRGGBB" tint). Presets: `soft`, `neon`.
    Glow,
    /// Chromatic aberration: `offset` (px), `angle` (degrees, uniform mode). Option `mode`:
    /// `edges` (none at the center) or `uniform`. Presets: `light`, `strong`.
    ChromaticAberration,
    /// Film grain, new every frame: `amount` (0 to 1), `size` (px). Option `grain`: `mono` or
    /// `color`. Random from `seed`. Presets: `film`, `vhs`.
    Grain,
    /// Glitch: `amount` (0 to 1), `block` (band height, px), `frequency` (Hz), `rgb` (color
    /// split, px). Random from `seed`. Presets: `micro`, `strong`.
    Glitch,
    /// Curves on the sRGB-encoded picture: master `m0`..`m4`, red `r0`..`r4`, green `g0`..`g4`,
    /// blue `b0`..`b4` = output (0 to 1) at the inputs 0, 0.25, 0.5, 0.75, 1 (smooth curve
    /// through them). Presets: `neutral`, `contrast` (S curve), `faded`.
    Curves,
    /// LUT `.cube` file: `amount` (0 to 1). The file (option `file`) is chosen in the app only;
    /// without a file the effect does nothing. Preset: `none`.
    Lut,
    /// Chroma key (green or blue screen): option `color` ("#RRGGBB" key), `tolerance` (0 to 1),
    /// `softness` (0 to 1, soft edge), `spill` (0 to 1, removes the key color reflected on the
    /// subject). Presets: `green`, `blue`.
    ChromaKey,
    /// Drop shadow and outline, read from the alpha (titles, shapes, images with transparency):
    /// `distance` (px), `angle` (degrees, 90 = down), `softness` (blur, px), `opacity` (0 to 1),
    /// `stroke_size` (outline, px, 0 = none). Options `color` (shadow) and `stroke_color`.
    /// Presets: `soft_shadow`, `outline`.
    DropShadow,
    /// Mosaic (pixelate): `size` (block, px). Presets: `medium`, `strong`.
    Mosaic,
}

/// An effect in the stack of a clip. Effects are applied in list order, after the clip is
/// decoded and before it is placed in the frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ClipEffect {
    /// Generated by the caller, unique among the effects of the clip.
    pub id: EffectId,
    pub kind: EffectKind,
    /// A disabled effect stays in the stack but does nothing (and costs nothing).
    pub enabled: bool,
    /// Random seed (shake): same seed, same movement, in the viewer and the export.
    pub seed: u32,
    /// Numeric parameters by key (see `EffectKind`); a missing key takes its default.
    pub params: BTreeMap<String, Animatable<f32>>,
    /// Text settings: `color` ("#RRGGBB", flash) and `look` (filter).
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

/// Unit of a parameter, for the UI and the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum ParamUnit {
    /// From -1 to 1, shown from -100 to 100.
    Signed,
    /// Fraction 0 to 1, shown as a percentage.
    Fraction,
    /// Sequence pixels.
    Pixels,
    Degrees,
    Hertz,
    Seconds,
    /// Already a percentage.
    Percent,
    /// Exposure stops.
    Ev,
    /// Frames of the sequence.
    Frames,
}

/// Description d'un paramètre (catalogue statique).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ParamSpec {
    key: &'static str,
    min: f32,
    max: f32,
    /// Valeur sans préréglage, et celle que « réinitialiser » remet.
    default: f32,
    unit: ParamUnit,
    /// Rangé sous « Avancé » (replié par défaut).
    advanced: bool,
}

/// Option texte d'un effet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OptionSpec {
    key: &'static str,
    default: &'static str,
    /// `None` = couleur « #RRGGBB » ; `Some` = une valeur de cette liste.
    choices: Option<&'static [&'static str]>,
    /// Rangée sous « Avancé ».
    advanced: bool,
    /// Chemin d'un fichier (LUT) : vide ou absolu, posé par l'app seulement.
    file: bool,
}

/// Option couleur « #RRGGBB ».
const fn color_option(key: &'static str, default: &'static str, advanced: bool) -> OptionSpec {
    OptionSpec {
        key,
        default,
        choices: None,
        advanced,
        file: false,
    }
}

/// Option fichier (chemin absolu d'une LUT `.cube`, vide = aucun).
const fn file_option(key: &'static str) -> OptionSpec {
    OptionSpec {
        key,
        default: "",
        choices: None,
        advanced: false,
        file: true,
    }
}

/// Option à choisir dans une liste.
const fn choice(
    key: &'static str,
    default: &'static str,
    choices: &'static [&'static str],
) -> OptionSpec {
    OptionSpec {
        key,
        default,
        choices: Some(choices),
        advanced: false,
        file: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PresetSpec {
    id: &'static str,
    /// Valeurs qui s'écartent des valeurs par défaut.
    values: &'static [(&'static str, f32)],
    options: &'static [(&'static str, &'static str)],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct EffectSpec {
    kind: EffectKind,
    params: &'static [ParamSpec],
    options: &'static [OptionSpec],
    presets: &'static [PresetSpec],
    /// Préréglage posé par un geste (« tap-in ») : glisser ou cliquer sans rien choisir.
    tap_in: &'static str,
}

// Raccourcis pour écrire le catalogue lisiblement (`const fn` : évaluées à la compilation).
const fn p(key: &'static str, min: f32, max: f32, default: f32, unit: ParamUnit) -> ParamSpec {
    ParamSpec {
        key,
        min,
        max,
        default,
        unit,
        advanced: false,
    }
}

const fn adv(spec: ParamSpec) -> ParamSpec {
    ParamSpec {
        advanced: true,
        ..spec
    }
}

const fn preset(id: &'static str, values: &'static [(&'static str, f32)]) -> PresetSpec {
    PresetSpec {
        id,
        values,
        options: &[],
    }
}

use ParamUnit as U;

const SHAKE: EffectSpec = EffectSpec {
    kind: EffectKind::Shake,
    params: &[
        p("amplitude", 0.0, 400.0, 8.0, U::Pixels),
        p("frequency", 0.1, 30.0, 2.0, U::Hertz),
        p("rotation", 0.0, 20.0, 0.3, U::Degrees),
        adv(p("zoom", 0.0, 50.0, 2.0, U::Percent)),
        adv(p("decay", 0.0, 10.0, 0.0, U::Seconds)),
        adv(p("motion_blur", 0.0, 1.0, 0.0, U::Fraction)),
    ],
    options: &[],
    presets: &[
        preset("handheld", &[]),
        preset(
            "impact",
            &[
                ("amplitude", 40.0),
                ("frequency", 12.0),
                ("rotation", 1.0),
                ("zoom", 5.0),
                ("decay", 0.4),
                ("motion_blur", 0.6),
            ],
        ),
        preset(
            "earthquake",
            &[
                ("amplitude", 80.0),
                ("frequency", 18.0),
                ("rotation", 3.0),
                ("zoom", 10.0),
                ("motion_blur", 0.4),
            ],
        ),
    ],
    tap_in: "handheld",
};

const FLASH: EffectSpec = EffectSpec {
    kind: EffectKind::Flash,
    params: &[
        p("strength", 0.0, 1.0, 1.0, U::Fraction),
        p("frames", 1.0, 120.0, 2.0, U::Frames),
        adv(p("offset", 0.0, 100_000.0, 0.0, U::Frames)),
    ],
    options: &[color_option("color", "#FFFFFF", true)],
    presets: &[
        preset("white", &[]),
        preset("soft", &[("strength", 0.6), ("frames", 8.0)]),
        PresetSpec {
            id: "black",
            values: &[("frames", 3.0)],
            options: &[("color", "#000000")],
        },
    ],
    tap_in: "white",
};

const GAUSSIAN_BLUR: EffectSpec = EffectSpec {
    kind: EffectKind::GaussianBlur,
    params: &[p("radius", 0.0, 200.0, 12.0, U::Pixels)],
    options: &[choice("edge", "extend", &BLUR_EDGES)],
    presets: &[
        preset("light", &[("radius", 4.0)]),
        preset("medium", &[]),
        preset("strong", &[("radius", 40.0)]),
    ],
    tap_in: "medium",
};

/// Bords d'un flou : étendus (l'image reste pleine) ou transparents (ils s'effacent).
pub const BLUR_EDGES: [&str; 2] = ["extend", "transparent"];

const DIRECTIONAL_BLUR: EffectSpec = EffectSpec {
    kind: EffectKind::DirectionalBlur,
    params: &[
        p("angle", -360.0, 360.0, 0.0, U::Degrees),
        p("length", 0.0, 1000.0, 40.0, U::Pixels),
    ],
    options: &[],
    presets: &[
        preset("horizontal", &[]),
        preset("vertical", &[("angle", 90.0)]),
    ],
    tap_in: "horizontal",
};

/// Modes du flou radial : zoom vers le centre ou rotation autour de lui.
pub const RADIAL_MODES: [&str; 2] = ["zoom", "spin"];

const RADIAL_BLUR: EffectSpec = EffectSpec {
    kind: EffectKind::RadialBlur,
    params: &[
        p("amount", 0.0, 100.0, 20.0, U::Percent),
        adv(p("center_x", -16384.0, 16384.0, 0.0, U::Pixels)),
        adv(p("center_y", -16384.0, 16384.0, 0.0, U::Pixels)),
    ],
    options: &[choice("mode", "zoom", &RADIAL_MODES)],
    presets: &[
        preset("zoom", &[]),
        PresetSpec {
            id: "swirl",
            values: &[("amount", 15.0)],
            options: &[("mode", "spin")],
        },
    ],
    tap_in: "zoom",
};

const SHARPEN: EffectSpec = EffectSpec {
    kind: EffectKind::Sharpen,
    params: &[
        p("amount", 0.0, 500.0, 60.0, U::Percent),
        p("radius", 0.5, 20.0, 1.5, U::Pixels),
    ],
    options: &[],
    presets: &[
        preset("light", &[]),
        preset("crisp", &[("amount", 150.0), ("radius", 2.5)]),
    ],
    tap_in: "light",
};

const GLOW: EffectSpec = EffectSpec {
    kind: EffectKind::Glow,
    params: &[
        p("threshold", 0.0, 1.0, 0.6, U::Fraction),
        p("radius", 0.0, 200.0, 24.0, U::Pixels),
        p("strength", 0.0, 400.0, 80.0, U::Percent),
    ],
    options: &[color_option("color", "#FFFFFF", false)],
    presets: &[
        preset("soft", &[]),
        PresetSpec {
            id: "neon",
            values: &[("threshold", 0.3), ("radius", 36.0), ("strength", 220.0)],
            options: &[("color", "#7FE0FF")],
        },
    ],
    tap_in: "soft",
};

/// Modes de l'aberration chromatique : vers les bords (nulle au centre) ou partout pareille.
pub const CHROMATIC_MODES: [&str; 2] = ["edges", "uniform"];

const CHROMATIC_ABERRATION: EffectSpec = EffectSpec {
    kind: EffectKind::ChromaticAberration,
    params: &[
        p("offset", 0.0, 100.0, 4.0, U::Pixels),
        adv(p("angle", -360.0, 360.0, 0.0, U::Degrees)),
    ],
    options: &[choice("mode", "edges", &CHROMATIC_MODES)],
    presets: &[preset("light", &[]), preset("strong", &[("offset", 14.0)])],
    tap_in: "light",
};

/// Grain en couleur ou en noir et blanc.
pub const GRAIN_KINDS: [&str; 2] = ["mono", "color"];

const GRAIN: EffectSpec = EffectSpec {
    kind: EffectKind::Grain,
    params: &[
        p("amount", 0.0, 1.0, 0.12, U::Fraction),
        p("size", 0.5, 8.0, 1.5, U::Pixels),
    ],
    options: &[choice("grain", "mono", &GRAIN_KINDS)],
    presets: &[
        preset("film", &[]),
        PresetSpec {
            id: "vhs",
            values: &[("amount", 0.3), ("size", 2.5)],
            options: &[("grain", "color")],
        },
    ],
    tap_in: "film",
};

/// Clés des points des courbes, dans l'ordre maître, rouge, vert, bleu, entrée 0 à 1.
pub const CURVE_KEYS: [&str; 20] = [
    "m0", "m1", "m2", "m3", "m4", "r0", "r1", "r2", "r3", "r4", "g0", "g1", "g2", "g3", "g4", "b0",
    "b1", "b2", "b3", "b4",
];

/// Un point de courbe : sortie 0 à 1, rangé sous « Avancé » (l'éditeur de courbes les montre).
const fn curve_point(key: &'static str, default: f32) -> ParamSpec {
    adv(p(key, 0.0, 1.0, default, U::Fraction))
}

const CURVES: EffectSpec = EffectSpec {
    kind: EffectKind::Curves,
    params: &[
        curve_point("m0", 0.0),
        curve_point("m1", 0.25),
        curve_point("m2", 0.5),
        curve_point("m3", 0.75),
        curve_point("m4", 1.0),
        curve_point("r0", 0.0),
        curve_point("r1", 0.25),
        curve_point("r2", 0.5),
        curve_point("r3", 0.75),
        curve_point("r4", 1.0),
        curve_point("g0", 0.0),
        curve_point("g1", 0.25),
        curve_point("g2", 0.5),
        curve_point("g3", 0.75),
        curve_point("g4", 1.0),
        curve_point("b0", 0.0),
        curve_point("b1", 0.25),
        curve_point("b2", 0.5),
        curve_point("b3", 0.75),
        curve_point("b4", 1.0),
    ],
    options: &[],
    presets: &[
        preset("neutral", &[]),
        preset("contrast", &[("m1", 0.18), ("m3", 0.82)]),
        preset(
            "faded",
            &[("m0", 0.08), ("m1", 0.3), ("m3", 0.74), ("m4", 0.92)],
        ),
    ],
    tap_in: "contrast",
};

const LUT: EffectSpec = EffectSpec {
    kind: EffectKind::Lut,
    params: &[p("amount", 0.0, 1.0, 1.0, U::Fraction)],
    options: &[file_option("file")],
    presets: &[preset("none", &[])],
    tap_in: "none",
};

const CHROMA_KEY: EffectSpec = EffectSpec {
    kind: EffectKind::ChromaKey,
    params: &[
        p("tolerance", 0.0, 1.0, 0.12, U::Fraction),
        p("softness", 0.0, 1.0, 0.08, U::Fraction),
        p("spill", 0.0, 1.0, 0.6, U::Fraction),
    ],
    options: &[color_option("color", "#00B140", false)],
    presets: &[
        preset("green", &[]),
        PresetSpec {
            id: "blue",
            values: &[],
            options: &[("color", "#0047BB")],
        },
    ],
    tap_in: "green",
};

const DROP_SHADOW: EffectSpec = EffectSpec {
    kind: EffectKind::DropShadow,
    params: &[
        p("distance", 0.0, 1000.0, 12.0, U::Pixels),
        p("angle", -360.0, 360.0, 45.0, U::Degrees),
        p("softness", 0.0, 200.0, 16.0, U::Pixels),
        p("opacity", 0.0, 1.0, 0.5, U::Fraction),
        p("stroke_size", 0.0, 100.0, 0.0, U::Pixels),
    ],
    options: &[
        color_option("color", "#000000", false),
        color_option("stroke_color", "#FFFFFF", false),
    ],
    presets: &[
        preset("soft_shadow", &[]),
        preset("outline", &[("opacity", 0.0), ("stroke_size", 6.0)]),
    ],
    tap_in: "soft_shadow",
};

const MOSAIC: EffectSpec = EffectSpec {
    kind: EffectKind::Mosaic,
    params: &[p("size", 2.0, 400.0, 24.0, U::Pixels)],
    options: &[],
    presets: &[preset("medium", &[]), preset("strong", &[("size", 60.0)])],
    tap_in: "medium",
};

const GLITCH: EffectSpec = EffectSpec {
    kind: EffectKind::Glitch,
    params: &[
        p("amount", 0.0, 1.0, 0.25, U::Fraction),
        p("block", 2.0, 400.0, 12.0, U::Pixels),
        p("frequency", 0.5, 30.0, 8.0, U::Hertz),
        p("rgb", 0.0, 100.0, 5.0, U::Pixels),
    ],
    options: &[],
    presets: &[
        preset("micro", &[]),
        preset(
            "strong",
            &[
                ("amount", 0.7),
                ("block", 40.0),
                ("frequency", 12.0),
                ("rgb", 16.0),
            ],
        ),
    ],
    tap_in: "micro",
};

const VIGNETTE: EffectSpec = EffectSpec {
    kind: EffectKind::Vignette,
    params: &[
        p("amount", 0.0, 1.0, 0.25, U::Fraction),
        p("radius", 0.0, 1.5, 0.85, U::Fraction),
        adv(p("softness", 0.0, 1.0, 0.6, U::Fraction)),
        adv(p("roundness", 0.0, 1.0, 1.0, U::Fraction)),
    ],
    options: &[],
    presets: &[
        preset("subtle", &[]),
        preset(
            "cinema",
            &[
                ("amount", 0.45),
                ("radius", 0.7),
                ("softness", 0.5),
                ("roundness", 0.5),
            ],
        ),
        preset(
            "tunnel",
            &[("amount", 0.9), ("radius", 0.35), ("softness", 0.3)],
        ),
    ],
    tap_in: "subtle",
};

const COLOR: EffectSpec = EffectSpec {
    kind: EffectKind::Color,
    params: &[
        p("exposure", -4.0, 4.0, 0.0, U::Ev),
        p("contrast", -1.0, 1.0, 0.0, U::Signed),
        p("saturation", -1.0, 1.0, 0.0, U::Signed),
        p("temperature", -1.0, 1.0, 0.0, U::Signed),
        p("tint", -1.0, 1.0, 0.0, U::Signed),
        adv(p("highlights", -1.0, 1.0, 0.0, U::Signed)),
        adv(p("shadows", -1.0, 1.0, 0.0, U::Signed)),
        adv(p("vibrance", -1.0, 1.0, 0.0, U::Signed)),
    ],
    options: &[],
    presets: &[
        preset("auto_soft", &[("contrast", 0.12), ("vibrance", 0.15)]),
        preset(
            "punchy",
            &[("contrast", 0.25), ("saturation", 0.15), ("vibrance", 0.2)],
        ),
        preset(
            "bright",
            &[("exposure", 0.35), ("shadows", 0.2), ("highlights", -0.15)],
        ),
        preset("neutral", &[]),
    ],
    tap_in: "auto_soft",
};

/// Les looks des filtres, dans l'ordre d'affichage. Faits maison (une correction et un virage
/// partiel), aucun fichier tiers.
pub const LOOKS: [&str; 8] = [
    "warm", "cool", "mono", "faded", "cinema", "vintage", "vivid", "night",
];

const FILTER: EffectSpec = EffectSpec {
    kind: EffectKind::Filter,
    params: &[p("amount", 0.0, 1.0, 1.0, U::Fraction)],
    options: &[choice("look", "cinema", &LOOKS)],
    presets: &[
        PresetSpec {
            id: "warm",
            values: &[],
            options: &[("look", "warm")],
        },
        PresetSpec {
            id: "cool",
            values: &[],
            options: &[("look", "cool")],
        },
        PresetSpec {
            id: "mono",
            values: &[],
            options: &[("look", "mono")],
        },
        PresetSpec {
            id: "faded",
            values: &[],
            options: &[("look", "faded")],
        },
        PresetSpec {
            id: "cinema",
            values: &[],
            options: &[("look", "cinema")],
        },
        PresetSpec {
            id: "vintage",
            values: &[],
            options: &[("look", "vintage")],
        },
        PresetSpec {
            id: "vivid",
            values: &[],
            options: &[("look", "vivid")],
        },
        PresetSpec {
            id: "night",
            values: &[],
            options: &[("look", "night")],
        },
    ],
    tap_in: "cinema",
};

/// Clés des huit réglages des coins, dans l'ordre haut-gauche, haut-droite, bas-droite, bas-gauche.
pub const CORNER_PIN_KEYS: [&str; 8] = [
    "tl_x", "tl_y", "tr_x", "tr_y", "br_x", "br_y", "bl_x", "bl_y",
];

const fn corner(key: &'static str) -> ParamSpec {
    p(key, -16384.0, 16384.0, 0.0, U::Pixels)
}

const CORNER_PIN: EffectSpec = EffectSpec {
    kind: EffectKind::CornerPin,
    params: &[
        corner("tl_x"),
        corner("tl_y"),
        corner("tr_x"),
        corner("tr_y"),
        corner("br_x"),
        corner("br_y"),
        corner("bl_x"),
        corner("bl_y"),
    ],
    options: &[],
    presets: &[preset("none", &[])],
    tap_in: "none",
};

/// Courbes du zoom d'impact : douce (accélère puis freine) ou sèche (part d'un coup).
pub const PUNCH_CURVES: [&str; 2] = ["smooth", "sharp"];

const PUNCH_IN: EffectSpec = EffectSpec {
    kind: EffectKind::PunchIn,
    params: &[
        p("amount", 0.5, 100.0, 4.0, U::Percent),
        p("frames", 1.0, 240.0, 6.0, U::Frames),
        p("release", 0.0, 480.0, 12.0, U::Frames),
        adv(p("offset", 0.0, 100_000.0, 0.0, U::Frames)),
        adv(p("repeat", 0.0, 480.0, 0.0, U::Frames)),
        adv(p("center_x", -16384.0, 16384.0, 0.0, U::Pixels)),
        adv(p("center_y", -16384.0, 16384.0, 0.0, U::Pixels)),
    ],
    options: &[choice("curve", "smooth", &PUNCH_CURVES)],
    presets: &[
        preset("light", &[]),
        PresetSpec {
            id: "strong",
            values: &[("amount", 12.0), ("frames", 2.0), ("release", 8.0)],
            options: &[("curve", "sharp")],
        },
        PresetSpec {
            id: "beat",
            values: &[
                ("amount", 6.0),
                ("frames", 1.0),
                ("release", 6.0),
                ("repeat", 12.0),
            ],
            options: &[("curve", "sharp")],
        },
    ],
    tap_in: "light",
};

const TRANSFORM: EffectSpec = EffectSpec {
    kind: EffectKind::Transform,
    params: &[
        p("position_x", -16384.0, 16384.0, 0.0, U::Pixels),
        p("position_y", -16384.0, 16384.0, 0.0, U::Pixels),
        p("scale", 0.0, 1000.0, 100.0, U::Percent),
        p("rotation", -3600.0, 3600.0, 0.0, U::Degrees),
        p("opacity", 0.0, 1.0, 1.0, U::Fraction),
        adv(p("anchor_x", -16384.0, 16384.0, 0.0, U::Pixels)),
        adv(p("anchor_y", -16384.0, 16384.0, 0.0, U::Pixels)),
        adv(p("motion_blur", 0.0, 1.0, 0.0, U::Fraction)),
    ],
    options: &[],
    presets: &[preset("none", &[])],
    tap_in: "none",
};

const CATALOG: [EffectSpec; 21] = [
    PUNCH_IN,
    SHAKE,
    TRANSFORM,
    FLASH,
    GAUSSIAN_BLUR,
    DIRECTIONAL_BLUR,
    RADIAL_BLUR,
    SHARPEN,
    GLOW,
    CHROMATIC_ABERRATION,
    GRAIN,
    GLITCH,
    VIGNETTE,
    COLOR,
    FILTER,
    CURVES,
    LUT,
    CHROMA_KEY,
    DROP_SHADOW,
    MOSAIC,
    CORNER_PIN,
];

impl EffectKind {
    fn spec(self) -> &'static EffectSpec {
        // Le catalogue contient chaque type une fois (testé) : le repli n'arrive jamais.
        CATALOG
            .iter()
            .find(|s| s.kind == self)
            .unwrap_or(&CATALOG[0])
    }

    fn param(self, key: &str) -> Option<&'static ParamSpec> {
        self.spec().params.iter().find(|p| p.key == key)
    }

    /// Les clés des paramètres de ce type d'effet, dans l'ordre du catalogue.
    pub fn param_keys(self) -> impl Iterator<Item = &'static str> {
        self.spec().params.iter().map(|p| p.key)
    }

    /// Le paramètre existe pour ce type d'effet.
    pub fn has_param(self, key: &str) -> bool {
        self.param(key).is_some()
    }

    /// Préréglage posé par un geste, sans choix.
    pub fn tap_in_preset(self) -> &'static str {
        self.spec().tap_in
    }

    /// Effet de mouvement : il déplace le calque entier PAR-DESSUS son cadre (`Motion`), sans
    /// jamais toucher au transform du clip.
    pub fn is_motion(self) -> bool {
        matches!(
            self,
            EffectKind::Shake | EffectKind::PunchIn | EffectKind::Transform
        )
    }

    /// L'effet tire au hasard à partir de `ClipEffect.seed` (réglable dans l'Inspector).
    pub fn is_seeded(self) -> bool {
        matches!(
            self,
            EffectKind::Shake | EffectKind::Grain | EffectKind::Glitch
        )
    }
}

/// Graine par défaut d'un effet : dérivée de son id (déterministe, sans aléatoire dans `apply`).
pub fn seed_from_id(id: &EffectId) -> u32 {
    // FNV-1a 32 bits : simple, stable d'une version de Rust à l'autre (contrairement au hasher
    // de la bibliothèque standard).
    id.0.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Un effet neuf : valeurs par défaut, puis celles du préréglage (`None` = celui du geste).
pub fn new_effect(
    id: EffectId,
    kind: EffectKind,
    preset: Option<&str>,
    seed: Option<u32>,
) -> Result<ClipEffect, String> {
    let mut effect = ClipEffect {
        seed: seed.unwrap_or_else(|| seed_from_id(&id)),
        id,
        kind,
        enabled: true,
        params: BTreeMap::new(),
        options: BTreeMap::new(),
    };
    apply_preset(&mut effect, preset.unwrap_or(kind.tap_in_preset()))?;
    Ok(effect)
}

/// Remet tous les paramètres et options d'un effet à ceux d'un préréglage. Les animations sont
/// remplacées : un préréglage est un point de départ.
pub fn apply_preset(effect: &mut ClipEffect, id: &str) -> Result<(), String> {
    let spec = effect.kind.spec();
    let Some(found) = spec.presets.iter().find(|p| p.id == id) else {
        let known: Vec<&str> = spec.presets.iter().map(|p| p.id).collect();
        return Err(format!(
            "unknown preset \"{id}\" for {:?} (known: {})",
            effect.kind,
            known.join(", ")
        ));
    };
    effect.params = spec
        .params
        .iter()
        .map(|p| (p.key.to_owned(), Animatable::Static(p.default)))
        .collect();
    for (key, value) in found.values {
        effect
            .params
            .insert((*key).to_owned(), Animatable::Static(*value));
    }
    // Un fichier choisi (LUT) reste : un préréglage règle l'effet, il ne retire pas le fichier.
    effect.options = spec
        .options
        .iter()
        .map(|o| {
            let kept = effect.options.get(o.key).filter(|_| o.file);
            (
                o.key.to_owned(),
                kept.map_or(o.default, String::as_str).to_owned(),
            )
        })
        .collect();
    for (key, value) in found.options {
        effect
            .options
            .insert((*key).to_owned(), (*value).to_owned());
    }
    Ok(())
}

/// Problème d'une valeur de paramètre (bornes), `None` si elle est acceptée.
pub fn value_problem(kind: EffectKind, key: &str, value: f32) -> Option<String> {
    let Some(spec) = kind.param(key) else {
        return Some(format!("{kind:?} has no parameter \"{key}\""));
    };
    if !value.is_finite() || value < spec.min || value > spec.max {
        return Some(format!(
            "parameter \"{key}\" = {value} is out of range ({} to {})",
            spec.min, spec.max
        ));
    }
    None
}

/// Problème d'une option posée par `SetEffect` ou `SetTrackEffect` (Bob et le MCP compris) :
/// comme `option_problem`, et un fichier n'y est jamais accepté (seule `SetEffectLut`,
/// réservée à l'app, pose un chemin).
pub fn settable_option_problem(kind: EffectKind, key: &str, value: &str) -> Option<String> {
    let file = kind.spec().options.iter().any(|o| o.key == key && o.file);
    if file {
        return Some(format!(
            "option \"{key}\" is a file: choose it in the app (SetEffectLut)"
        ));
    }
    option_problem(kind, key, value)
}

/// Problème d'une option (clé inconnue, couleur ou look invalide).
pub fn option_problem(kind: EffectKind, key: &str, value: &str) -> Option<String> {
    let Some(spec) = kind.spec().options.iter().find(|o| o.key == key) else {
        return Some(format!("{kind:?} has no option \"{key}\""));
    };
    if spec.file {
        return crate::lut::path_problem(value);
    }
    match spec.choices {
        None if crate::graphics::parse_color(value).is_none() || value.len() != 7 => {
            Some(format!("option \"{key}\" must be a \"#RRGGBB\" color"))
        }
        Some(choices) if !choices.contains(&value) => Some(format!(
            "option \"{key}\" must be one of: {}",
            choices.join(", ")
        )),
        _ => None,
    }
}

/// Problème d'un effet (paramètre inconnu ou hors bornes, option invalide), `None` s'il est valide.
pub fn effect_problem(effect: &ClipEffect) -> Option<String> {
    if effect.id.0.is_empty() || effect.id.0.len() > MAX_EFFECT_ID_LEN {
        return Some(format!(
            "effect ids must have 1 to {MAX_EFFECT_ID_LEN} characters"
        ));
    }
    for (key, anim) in &effect.params {
        let values: Vec<f32> = match anim {
            Animatable::Static(v) => vec![*v],
            Animatable::Keyframed(keys) => keys.iter().map(|k| k.value).collect(),
        };
        if let Some(problem) = values
            .iter()
            .find_map(|v| value_problem(effect.kind, key, *v))
        {
            return Some(format!("effect {}: {problem}", effect.id));
        }
    }
    for (key, value) in &effect.options {
        if let Some(problem) = option_problem(effect.kind, key, value) {
            return Some(format!("effect {}: {problem}", effect.id));
        }
    }
    None
}

/// Problème d'une pile d'effets (nombre plafonné, ids uniques, chaque effet valide).
pub fn stack_problem(effects: &[ClipEffect]) -> Option<String> {
    if effects.len() > MAX_EFFECTS_PER_CLIP {
        return Some(format!(
            "{} effects on one clip (at most {MAX_EFFECTS_PER_CLIP})",
            effects.len()
        ));
    }
    for (i, effect) in effects.iter().enumerate() {
        if effects[..i].iter().any(|e| e.id == effect.id) {
            return Some(format!("effect id \"{}\" is used twice", effect.id));
        }
        if let Some(problem) = effect_problem(effect) {
            return Some(problem);
        }
    }
    None
}

// ---------------------------------------------------------------------------------------
// Évaluation à un instant
// ---------------------------------------------------------------------------------------

/// Valeur d'un paramètre à l'instant `local` du clip, bornée ; défaut si absent.
pub fn param_at(effect: &ClipEffect, key: &str, local: Flicks) -> f32 {
    let Some(spec) = effect.kind.param(key) else {
        return 0.0;
    };
    match effect.params.get(key) {
        Some(anim) => anim.value_at(local).clamp(spec.min, spec.max),
        None => spec.default,
    }
}

fn option<'a>(effect: &'a ClipEffect, key: &str) -> &'a str {
    effect.options.get(key).map_or_else(
        || {
            effect
                .kind
                .spec()
                .options
                .iter()
                .find(|o| o.key == key)
                .map_or("", |o| o.default)
        },
        String::as_str,
    )
}

/// Une option couleur « #RRGGBB » en sRGB droit (0 à 1), blanc si elle est illisible.
fn color_option_at(effect: &ClipEffect, key: &str) -> [f32; 3] {
    let [r, g, b, _] =
        crate::graphics::parse_color(option(effect, key)).unwrap_or([255, 255, 255, 255]);
    [r, g, b].map(|c| f32::from(c) / 255.0)
}

/// Réglage de couleur complet (correction et looks), en lumière linéaire. Tout à 0 = inchangé.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ColorGrade {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    /// Noirs relevés, 0 à 1.
    pub fade: f32,
    /// Teintes du virage partiel (degrés) et sa quantité.
    pub split_shadows: f32,
    pub split_highlights: f32,
    pub split_amount: f32,
    /// Noir et blanc, 0 à 1.
    pub mono: f32,
}

impl ColorGrade {
    /// Aucun changement (la passe peut être sautée).
    pub fn is_neutral(&self) -> bool {
        [
            self.exposure,
            self.contrast,
            self.highlights,
            self.shadows,
            self.saturation,
            self.vibrance,
            self.temperature,
            self.tint,
            self.fade,
            self.split_amount,
            self.mono,
        ]
        .iter()
        .all(|v| v.abs() < 1e-4)
    }

    /// Le réglage rapproché de « inchangé » : `amount` 0 = neutre, 1 = tel quel. Les teintes
    /// du virage ne sont pas des quantités : elles restent.
    fn scaled(self, amount: f32) -> ColorGrade {
        ColorGrade {
            exposure: self.exposure * amount,
            contrast: self.contrast * amount,
            highlights: self.highlights * amount,
            shadows: self.shadows * amount,
            saturation: self.saturation * amount,
            vibrance: self.vibrance * amount,
            temperature: self.temperature * amount,
            tint: self.tint * amount,
            fade: self.fade * amount,
            split_amount: self.split_amount * amount,
            mono: self.mono * amount,
            ..self
        }
    }
}

/// Le réglage d'un look (filtre), à pleine force.
pub fn look_grade(look: &str) -> ColorGrade {
    let base = ColorGrade {
        split_shadows: 200.0,
        split_highlights: 35.0,
        ..ColorGrade::default()
    };
    match look {
        "warm" => ColorGrade {
            temperature: 0.35,
            tint: 0.05,
            vibrance: 0.15,
            split_amount: 0.1,
            ..base
        },
        "cool" => ColorGrade {
            temperature: -0.35,
            tint: -0.03,
            contrast: 0.05,
            ..base
        },
        "mono" => ColorGrade {
            mono: 1.0,
            contrast: 0.2,
            ..base
        },
        "faded" => ColorGrade {
            fade: 0.25,
            contrast: -0.2,
            saturation: -0.25,
            ..base
        },
        "cinema" => ColorGrade {
            contrast: 0.2,
            saturation: -0.1,
            highlights: -0.2,
            split_shadows: 190.0,
            split_highlights: 30.0,
            split_amount: 0.35,
            ..base
        },
        "vintage" => ColorGrade {
            fade: 0.15,
            temperature: 0.2,
            saturation: -0.3,
            split_shadows: 120.0,
            split_amount: 0.2,
            ..base
        },
        "vivid" => ColorGrade {
            contrast: 0.15,
            vibrance: 0.5,
            saturation: 0.15,
            ..base
        },
        "night" => ColorGrade {
            exposure: -0.7,
            temperature: -0.5,
            saturation: -0.35,
            contrast: 0.15,
            ..base
        },
        _ => base,
    }
}

/// Ce qu'un effet fait aux pixels d'un calque à un instant (le rendu le dessine tel quel).
/// Distances en pixels de SÉQUENCE, couleurs en sRGB droit (0 à 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageEffect {
    /// Flou gaussien, rayon ; `transparent` : les bords s'effacent au lieu d'être étendus.
    Blur {
        radius: f32,
        transparent: bool,
    },
    /// Flou le long d'un mouvement (tremblement) : vecteur du déplacement.
    MotionBlur {
        dx: f32,
        dy: f32,
    },
    /// Flou directionnel : vecteur de la traînée.
    DirectionalBlur {
        dx: f32,
        dy: f32,
    },
    /// Flou radial : rotation (`spin`) ou zoom autour de `center` (pixels de séquence depuis le
    /// centre du calque) ; `amount` = fraction de la distance (zoom) ou degrés (rotation).
    RadialBlur {
        spin: bool,
        center: [f32; 2],
        amount: f32,
    },
    /// Netteté : masque flou de rayon `radius`, renforcé `amount` fois (1 = 100 %).
    Sharpen {
        amount: f32,
        radius: f32,
    },
    /// Lueur : ce qui dépasse `threshold` (luminance), flouté de `radius` px, ajouté `strength`
    /// fois (1 = 100 %) dans la teinte `tint` (sRGB droit, 0 à 1).
    Glow {
        threshold: f32,
        radius: f32,
        strength: f32,
        tint: [f32; 3],
    },
    /// Aberration chromatique : rouge et bleu décalés de `(dx, dy)` px en sens opposés ;
    /// `edges` : nul au centre, plein aux bords.
    Chromatic {
        dx: f32,
        dy: f32,
        edges: bool,
    },
    /// Grain : `amount` 0 à 1, grains de `size` px, couleur ou noir et blanc, tirage par
    /// `seed` et par image (`frame`, image de la séquence depuis le début du clip).
    Grain {
        amount: f32,
        size: f32,
        color: bool,
        seed: u32,
        frame: i64,
    },
    /// Glitch : bandes de `block` px décalées au hasard, couleurs séparées de `rgb` px ;
    /// nouveau tirage à chaque `step`.
    Glitch {
        amount: f32,
        block: f32,
        rgb: f32,
        seed: u32,
        step: i64,
    },
    /// Courbes : 5 points (x = 0, ¼, ½, ¾, 1) des courbes maître, rouge, vert, bleu, dans
    /// l'ordre de `CURVE_KEYS`, appliquées aux valeurs encodées en sRGB (comme à l'œil).
    Curves {
        points: [f32; 20],
    },
    /// LUT `.cube` : `key` = `lut::lut_key` du chemin (la table est lue et envoyée au rendu par
    /// l'app), mêlée à l'image à `amount` (0 à 1).
    Lut {
        key: u64,
        amount: f32,
    },
    /// Clé chroma : `color` (sRGB droit) devient transparente à `tolerance` près (0 à 1), bord
    /// adouci sur `softness`, reflet de la clé retiré du sujet à `spill`.
    ChromaKey {
        color: [f32; 3],
        tolerance: f32,
        softness: f32,
        spill: f32,
    },
    /// Ombre portée et contour, lus sur l'alpha : contour de `stroke` px derrière la forme,
    /// ombre décalée de `(dx, dy)` px, floutée de `softness` px, d'opacité `opacity`.
    Shadow {
        dx: f32,
        dy: f32,
        softness: f32,
        opacity: f32,
        color: [f32; 3],
        stroke: f32,
        stroke_color: [f32; 3],
    },
    /// Mosaïque : blocs de `size` px.
    Mosaic {
        size: f32,
    },
    Color(ColorGrade),
    Vignette {
        amount: f32,
        radius: f32,
        softness: f32,
        roundness: f32,
    },
    /// Déplacement des quatre coins (haut-gauche, haut-droite, bas-droite, bas-gauche, x puis y),
    /// en pixels de la SOURCE ; jamais tout à zéro (alors pas d'effet).
    CornerPin {
        offsets: [f32; 8],
    },
    /// Mélange vers une couleur, `amount` 0 = image inchangée.
    Flash {
        color: [f32; 3],
        amount: f32,
    },
}

/// Mouvement ajouté à un calque par ses effets de mouvement (tremblement, zoom d'impact,
/// transformer) à un instant. Il s'ajoute AU RENDU, par-dessus le cadre du clip : le transform
/// du clip et ses keyframes ne changent jamais.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// Pixels de séquence.
    pub dx: f32,
    pub dy: f32,
    /// Degrés.
    pub rotation: f32,
    /// Facteur d'échelle (zoom de compensation, zoom d'impact), 1 = inchangé.
    pub scale: f32,
    /// Facteur d'opacité (transformer), 1 = inchangé.
    pub opacity: f32,
}

impl Motion {
    pub const NONE: Motion = Motion {
        dx: 0.0,
        dy: 0.0,
        rotation: 0.0,
        scale: 1.0,
        opacity: 1.0,
    };

    /// Les deux mouvements à la suite (décalages et rotations s'ajoutent, échelles et
    /// opacités se multiplient).
    pub fn then(self, other: Motion) -> Motion {
        Motion {
            dx: self.dx + other.dx,
            dy: self.dy + other.dy,
            rotation: self.rotation + other.rotation,
            scale: self.scale * other.scale,
            opacity: self.opacity * other.opacity,
        }
    }

    /// Échelle `scale` et rotation `rotation` faites autour du point `pivot` (pixels de séquence
    /// depuis le point d'ancrage du calque) plutôt qu'autour du calque : le décalage qui garde le pivot en
    /// place s'ajoute. Exact pour un clip à l'échelle 1 sans rotation ; sinon le pivot est
    /// approché (le cadre du clip n'est pas connu ici).
    fn around(mut self, pivot: (f32, f32)) -> Motion {
        let (px, py) = pivot;
        if px == 0.0 && py == 0.0 {
            return self;
        }
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        // Où le pivot arrive après l'échelle et la rotation autour du centre (y vers le bas).
        let x = self.scale * (px * cos - py * sin);
        let y = self.scale * (px * sin + py * cos);
        self.dx += px - x;
        self.dy += py - y;
        self
    }
}

/// Effets d'un clip à l'instant `local` : le mouvement (effets de mouvement) et les effets
/// d'image, dans l'ordre de la pile. Les effets désactivés sont ignorés (aucun coût au rendu) ;
/// un effet sans effet visible à cet instant (flash fini, flou nul) aussi.
pub fn evaluate_stack(
    effects: &[ClipEffect],
    local: Flicks,
    fps: Rational,
) -> (Motion, Vec<ImageEffect>) {
    let mut motion = Motion::NONE;
    let mut images = Vec::new();
    let mut blur_of_motion: Option<(f32, f32)> = None;
    for effect in effects.iter().filter(|e| e.enabled) {
        if effect.kind.is_motion() {
            let now = motion_of(effect, local, fps);
            motion = motion.then(now);
            let blur = param_at(effect, "motion_blur", local);
            if blur > 0.0 {
                // Déplacement pendant un obturateur à 180° en 24 i/s (1/48 s), indépendant de
                // la cadence : la même image au viewer et à l'export.
                let before = motion_of(effect, local - Flicks(FLICKS_PER_SECOND / 48), fps);
                let (x, y) = blur_of_motion.unwrap_or((0.0, 0.0));
                blur_of_motion = Some((
                    x + (now.dx - before.dx) * blur,
                    y + (now.dy - before.dy) * blur,
                ));
            }
            continue;
        }
        if let Some(image) = image_effect(effect, local, fps) {
            images.push(image);
        }
    }
    // Le flou de mouvement suit le déplacement du calque entier : après ses effets d'image.
    if let Some((dx, dy)) = blur_of_motion
        && dx.hypot(dy) >= 0.5
    {
        images.push(ImageEffect::MotionBlur { dx, dy });
    }
    (motion, images)
}

/// Un effet d'image évalué, `None` s'il ne change rien à cet instant.
fn image_effect(effect: &ClipEffect, local: Flicks, fps: Rational) -> Option<ImageEffect> {
    let v = |key: &str| param_at(effect, key, local);
    match effect.kind {
        EffectKind::Shake | EffectKind::PunchIn | EffectKind::Transform => None,
        EffectKind::GaussianBlur => {
            let radius = v("radius");
            (radius > 0.0).then_some(ImageEffect::Blur {
                radius,
                transparent: option(effect, "edge") == "transparent",
            })
        }
        EffectKind::DirectionalBlur => {
            let length = v("length");
            let (sin, cos) = v("angle").to_radians().sin_cos();
            (length >= 0.5).then_some(ImageEffect::DirectionalBlur {
                dx: length * cos,
                dy: length * sin,
            })
        }
        EffectKind::RadialBlur => {
            let amount = v("amount");
            let spin = option(effect, "mode") == "spin";
            (amount > 0.0).then_some(ImageEffect::RadialBlur {
                spin,
                center: [v("center_x"), v("center_y")],
                // Rotation : 100 % = 90° ; zoom : part de la distance au centre.
                amount: if spin { amount * 0.9 } else { amount / 100.0 },
            })
        }
        EffectKind::Sharpen => {
            let amount = v("amount") / 100.0;
            (amount > 0.0).then_some(ImageEffect::Sharpen {
                amount,
                radius: v("radius"),
            })
        }
        EffectKind::Glow => {
            let strength = v("strength") / 100.0;
            (strength > 0.0).then(|| ImageEffect::Glow {
                threshold: v("threshold"),
                radius: v("radius"),
                strength,
                tint: color_option_at(effect, "color"),
            })
        }
        EffectKind::ChromaticAberration => {
            let offset = v("offset");
            let (sin, cos) = v("angle").to_radians().sin_cos();
            (offset > 0.0).then(|| ImageEffect::Chromatic {
                dx: offset * cos,
                dy: offset * sin,
                edges: option(effect, "mode") == "edges",
            })
        }
        EffectKind::Grain => {
            let amount = v("amount");
            (amount > 0.0).then(|| ImageEffect::Grain {
                amount,
                size: v("size"),
                color: option(effect, "grain") == "color",
                seed: effect.seed,
                // Un grain neuf à chaque image de la séquence.
                frame: local.to_frame_floor(fps),
            })
        }
        EffectKind::Glitch => {
            let amount = v("amount");
            // Le tirage change `frequency` fois par seconde (phase en secondes, jamais stockée).
            let step = (local.as_seconds_f64() * f64::from(v("frequency"))).floor() as i64;
            (amount > 0.0).then(|| ImageEffect::Glitch {
                amount,
                block: v("block"),
                rgb: v("rgb"),
                seed: effect.seed,
                step,
            })
        }
        EffectKind::Curves => {
            let points: [f32; 20] = std::array::from_fn(|i| v(CURVE_KEYS[i]));
            let neutral = points
                .iter()
                .enumerate()
                .all(|(i, y)| (y - (i % 5) as f32 / 4.0).abs() < 1e-4);
            (!neutral).then_some(ImageEffect::Curves { points })
        }
        EffectKind::Lut => {
            let file = option(effect, "file");
            let amount = v("amount");
            (!file.is_empty() && amount > 0.0).then(|| ImageEffect::Lut {
                key: crate::lut::lut_key(file),
                amount,
            })
        }
        EffectKind::ChromaKey => Some(ImageEffect::ChromaKey {
            color: color_option_at(effect, "color"),
            tolerance: v("tolerance"),
            softness: v("softness"),
            spill: v("spill"),
        }),
        EffectKind::DropShadow => {
            let distance = v("distance");
            let (sin, cos) = v("angle").to_radians().sin_cos();
            let opacity = v("opacity");
            let stroke = v("stroke_size");
            (opacity > 0.0 || stroke > 0.0).then(|| ImageEffect::Shadow {
                dx: distance * cos,
                dy: distance * sin,
                softness: v("softness"),
                opacity,
                color: color_option_at(effect, "color"),
                stroke,
                stroke_color: color_option_at(effect, "stroke_color"),
            })
        }
        EffectKind::Mosaic => Some(ImageEffect::Mosaic { size: v("size") }),
        EffectKind::Vignette => {
            let amount = v("amount");
            (amount > 0.0).then_some(ImageEffect::Vignette {
                amount,
                radius: v("radius"),
                softness: v("softness"),
                roundness: v("roundness"),
            })
        }
        EffectKind::Color => {
            let grade = ColorGrade {
                exposure: v("exposure"),
                contrast: v("contrast"),
                saturation: v("saturation"),
                temperature: v("temperature"),
                tint: v("tint"),
                highlights: v("highlights"),
                shadows: v("shadows"),
                vibrance: v("vibrance"),
                ..ColorGrade::default()
            };
            (!grade.is_neutral()).then_some(ImageEffect::Color(grade))
        }
        EffectKind::Filter => {
            let grade = look_grade(option(effect, "look")).scaled(v("amount"));
            (!grade.is_neutral()).then_some(ImageEffect::Color(grade))
        }
        EffectKind::CornerPin => {
            let offsets = CORNER_PIN_KEYS.map(v);
            offsets
                .iter()
                .any(|o| o.abs() > 1e-3)
                .then_some(ImageEffect::CornerPin { offsets })
        }
        EffectKind::Flash => {
            // Image du clip, comptée depuis le début du flash : 1 sur la première, puis une
            // décroissance linéaire jusqu'à 0 après `frames` images.
            let frame = local.to_frame_floor(fps) - v("offset").round() as i64;
            let frames = v("frames").round().max(1.0);
            if frame < 0 || frame as f32 >= frames {
                return None;
            }
            let amount = v("strength") * (1.0 - frame as f32 / frames);
            (amount > 0.0).then_some(ImageEffect::Flash {
                color: color_option_at(effect, "color"),
                amount,
            })
        }
    }
}

/// Nombre pseudo-aléatoire dans [-1, 1] pour (graine, canal, entier) : un hachage entier,
/// identique sur toutes les machines.
fn hash_unit(seed: u32, channel: u32, i: i64) -> f32 {
    let mut h = seed
        ^ channel.wrapping_mul(0x9E37_79B9)
        ^ (i as u32).wrapping_mul(0x85EB_CA6B)
        ^ ((i >> 32) as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Bruit lisse (« value noise ») : valeurs aléatoires aux entiers, reliées par une courbe douce.
fn smooth_noise(seed: u32, channel: u32, x: f64) -> f32 {
    let i = x.floor();
    let f = (x - i) as f32;
    let i = i as i64;
    let t = f * f * (3.0 - 2.0 * f);
    let a = hash_unit(seed, channel, i);
    let b = hash_unit(seed, channel, i + 1);
    a + (b - a) * t
}

/// Le tremblement d'un effet `Shake` à l'instant `local` du clip.
pub fn shake_at(effect: &ClipEffect, local: Flicks) -> Motion {
    let v = |key: &str| param_at(effect, key, local);
    let amplitude = v("amplitude");
    let frequency = f64::from(v("frequency").max(0.01));
    let rotation = v("rotation");
    let decay = v("decay");
    // Secondes depuis le début du clip : le bruit n'a besoin que d'une phase, jamais stockée.
    let t = local.as_seconds_f64().max(0.0);
    let envelope = if decay > 0.0 {
        (1.0 - t as f32 / decay).max(0.0).powi(2)
    } else {
        1.0
    };
    // Deux octaves de bruit : le mouvement principal et un frémissement plus rapide.
    let noise = |channel: u32| {
        let x = t * frequency;
        0.7 * smooth_noise(effect.seed, channel, x)
            + 0.3 * smooth_noise(effect.seed, channel + 8, x * 2.3)
    };
    Motion {
        dx: amplitude * envelope * noise(0),
        dy: amplitude * envelope * noise(1),
        rotation: rotation * envelope * noise(2),
        scale: 1.0 + v("zoom") / 100.0,
        opacity: 1.0,
    }
}

/// Le mouvement d'un effet de mouvement à l'instant `local` du clip (`Motion::NONE` pour un
/// autre effet).
pub fn motion_of(effect: &ClipEffect, local: Flicks, fps: Rational) -> Motion {
    match effect.kind {
        EffectKind::Shake => shake_at(effect, local),
        EffectKind::PunchIn => punch_in_at(effect, local, fps),
        EffectKind::Transform => transform_at(effect, local),
        _ => Motion::NONE,
    }
}

/// Part du zoom d'impact (0 = au repos, 1 = au plus fort) à l'image `frame` (fractionnaire)
/// comptée depuis le début du zoom. Calcul pur, partagé par l'évaluation et les tests.
pub fn punch_envelope(frame: f64, attack: f64, release: f64, repeat: f64, sharp: bool) -> f32 {
    if frame < 0.0 {
        return 0.0;
    }
    // Battement : le zoom recommence toutes les `repeat` images.
    let phase = if repeat >= 1.0 { frame % repeat } else { frame };
    // Douce : accélère puis freine (smoothstep) ; sèche : part d'un coup puis freine.
    let shape = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        if sharp {
            1.0 - (1.0 - x).powi(3)
        } else {
            x * x * (3.0 - 2.0 * x)
        }
    };
    let attack = attack.max(1.0);
    let value = if phase < attack {
        shape(phase / attack)
    } else if release <= 0.0 {
        1.0
    } else if phase < attack + release {
        1.0 - shape((phase - attack) / release)
    } else {
        0.0
    };
    value as f32
}

/// Le zoom d'impact d'un effet `PunchIn` à l'instant `local` du clip.
fn punch_in_at(effect: &ClipEffect, local: Flicks, fps: Rational) -> Motion {
    let v = |key: &str| param_at(effect, key, local);
    // Images (fractionnaires) depuis le début du zoom : la montée est lisse même entre deux
    // images de la séquence. Le temps reste en flicks, seule la phase est un flottant.
    let frame = local.as_seconds_f64() * fps.as_f64() - f64::from(v("offset").round());
    let envelope = punch_envelope(
        frame,
        f64::from(v("frames").round()),
        f64::from(v("release").round()),
        f64::from(v("repeat").round()),
        option(effect, "curve") == "sharp",
    );
    Motion {
        scale: 1.0 + v("amount") / 100.0 * envelope,
        ..Motion::NONE
    }
    .around((v("center_x"), v("center_y")))
}

/// Le mouvement d'un effet `Transform` à l'instant `local` du clip.
fn transform_at(effect: &ClipEffect, local: Flicks) -> Motion {
    let v = |key: &str| param_at(effect, key, local);
    Motion {
        dx: 0.0,
        dy: 0.0,
        rotation: v("rotation"),
        scale: v("scale") / 100.0,
        opacity: v("opacity"),
    }
    .around((v("anchor_x"), v("anchor_y")))
    .then(Motion {
        dx: v("position_x"),
        dy: v("position_y"),
        ..Motion::NONE
    })
}

// ---------------------------------------------------------------------------------------
// Catalogue pour l'UI et l'agent
// ---------------------------------------------------------------------------------------

/// One parameter of an effect, for the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EffectParamInfo {
    pub key: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: ParamUnit,
    pub advanced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EffectOptionInfo {
    pub key: String,
    pub default: String,
    /// Empty = a "#RRGGBB" color; otherwise the allowed values.
    pub choices: Vec<String>,
    /// Shown under "Advanced".
    pub advanced: bool,
    /// A file path (LUT), set by the app only (`SetEffectLut`); empty = none.
    pub file: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EffectPresetInfo {
    pub id: String,
    /// Every parameter of the effect with this preset (defaults included).
    pub values: BTreeMap<String, f32>,
    pub options: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EffectInfo {
    pub kind: EffectKind,
    pub params: Vec<EffectParamInfo>,
    pub options: Vec<EffectOptionInfo>,
    pub presets: Vec<EffectPresetInfo>,
    /// Preset applied by a drag or a click, without choosing.
    pub tap_in: String,
    /// Moves the whole layer on top of its frame (shake, punch-in, transform).
    pub motion: bool,
    /// Uses `ClipEffect.seed` (shown in the settings).
    pub seeded: bool,
}

/// Le catalogue complet pour l'UI.
pub fn catalog() -> Vec<EffectInfo> {
    CATALOG
        .iter()
        .map(|spec| EffectInfo {
            kind: spec.kind,
            params: spec
                .params
                .iter()
                .map(|p| EffectParamInfo {
                    key: p.key.to_owned(),
                    min: p.min,
                    max: p.max,
                    default: p.default,
                    unit: p.unit,
                    advanced: p.advanced,
                })
                .collect(),
            options: spec
                .options
                .iter()
                .map(|o| EffectOptionInfo {
                    key: o.key.to_owned(),
                    default: o.default.to_owned(),
                    choices: o
                        .choices
                        .unwrap_or(&[])
                        .iter()
                        .map(|c| (*c).to_owned())
                        .collect(),
                    advanced: o.advanced,
                    file: o.file,
                })
                .collect(),
            presets: spec
                .presets
                .iter()
                .map(|preset| {
                    let mut effect = ClipEffect {
                        id: EffectId::new("preset"),
                        kind: spec.kind,
                        enabled: true,
                        seed: 0,
                        params: BTreeMap::new(),
                        options: BTreeMap::new(),
                    };
                    // Un préréglage du catalogue existe toujours (testé) : rien à rattraper.
                    let _ = apply_preset(&mut effect, preset.id);
                    EffectPresetInfo {
                        id: preset.id.to_owned(),
                        values: effect
                            .params
                            .iter()
                            .map(|(k, v)| (k.clone(), v.value_at(Flicks::ZERO)))
                            .collect(),
                        options: effect.options,
                    }
                })
                .collect(),
            tap_in: spec.tap_in.to_owned(),
            motion: spec.kind.is_motion(),
            seeded: spec.kind.is_seeded(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(kind: EffectKind, preset: Option<&str>) -> ClipEffect {
        new_effect(EffectId::new("e1"), kind, preset, Some(42)).unwrap()
    }

    #[test]
    fn every_kind_appears_once_in_the_catalog_with_its_tap_in_preset() {
        for spec in CATALOG {
            assert_eq!(CATALOG.iter().filter(|s| s.kind == spec.kind).count(), 1);
            assert!(spec.presets.iter().any(|p| p.id == spec.tap_in));
        }
    }

    #[test]
    fn every_preset_and_default_is_within_the_parameter_bounds() {
        for spec in CATALOG {
            for param in spec.params {
                assert!(param.min <= param.default && param.default <= param.max);
            }
            for preset in spec.presets {
                let e = effect(spec.kind, Some(preset.id));
                assert_eq!(effect_problem(&e), None, "{:?} {}", spec.kind, preset.id);
            }
        }
    }

    #[test]
    fn an_unknown_preset_is_refused_with_the_known_ones() {
        let err =
            new_effect(EffectId::new("e"), EffectKind::Vignette, Some("x"), None).unwrap_err();
        assert!(err.contains("subtle"));
    }

    #[test]
    fn the_same_seed_gives_the_same_shake_and_another_seed_another_one() {
        let mut e = effect(EffectKind::Shake, Some("impact"));
        let at = Flicks(FLICKS_PER_SECOND / 10);
        let a = shake_at(&e, at);
        assert_eq!(a, shake_at(&e, at));
        assert!(a.dx.abs() <= 40.0 && a.dx != 0.0);
        e.seed = 43;
        assert_ne!(a, shake_at(&e, at));
    }

    #[test]
    fn an_impact_shake_stops_after_its_decay() {
        let e = effect(EffectKind::Shake, Some("impact"));
        let later = shake_at(&e, Flicks::from_seconds(1));
        assert_eq!((later.dx, later.dy, later.rotation), (0.0, 0.0, 0.0));
    }

    #[test]
    fn a_two_frame_flash_is_full_then_half_then_gone() {
        let e = effect(EffectKind::Flash, None);
        let fps = Rational::new_unchecked(25, 1);
        let at = |frame: i64| match evaluate_stack(
            std::slice::from_ref(&e),
            Flicks::from_frame(frame, fps),
            fps,
        )
        .1
        .first()
        {
            Some(ImageEffect::Flash { amount, .. }) => *amount,
            _ => 0.0,
        };
        assert_eq!((at(0), at(1), at(2)), (1.0, 0.5, 0.0));
    }

    #[test]
    fn a_disabled_effect_gives_nothing_to_draw() {
        let mut e = effect(EffectKind::GaussianBlur, None);
        let fps = Rational::new_unchecked(25, 1);
        assert_eq!(
            evaluate_stack(std::slice::from_ref(&e), Flicks::ZERO, fps)
                .1
                .len(),
            1
        );
        e.enabled = false;
        let (motion, images) = evaluate_stack(&[e], Flicks::ZERO, fps);
        assert!(images.is_empty());
        assert_eq!(motion, Motion::NONE);
    }

    #[test]
    fn a_filter_at_zero_amount_and_a_neutral_color_cost_nothing() {
        let fps = Rational::new_unchecked(25, 1);
        let mut filter = effect(EffectKind::Filter, Some("vintage"));
        filter
            .params
            .insert("amount".into(), Animatable::Static(0.0));
        let neutral = effect(EffectKind::Color, Some("neutral"));
        assert!(
            evaluate_stack(&[filter, neutral], Flicks::ZERO, fps)
                .1
                .is_empty()
        );
    }

    #[test]
    fn a_stack_too_long_or_with_twice_the_same_id_is_refused() {
        let one = effect(EffectKind::Vignette, None);
        assert!(stack_problem(&[one.clone(), one.clone()]).is_some());
        let many: Vec<ClipEffect> = (0..=MAX_EFFECTS_PER_CLIP)
            .map(|i| {
                new_effect(
                    EffectId::new(format!("e{i}")),
                    EffectKind::Color,
                    None,
                    None,
                )
                .unwrap()
            })
            .collect();
        assert!(stack_problem(&many).is_some());
        assert_eq!(stack_problem(&many[..MAX_EFFECTS_PER_CLIP]), None);
    }

    #[test]
    fn hostile_values_are_refused() {
        let mut e = effect(EffectKind::GaussianBlur, None);
        e.params
            .insert("radius".into(), Animatable::Static(f32::NAN));
        assert!(effect_problem(&e).is_some());
        e.params.insert("radius".into(), Animatable::Static(1.0e9));
        assert!(effect_problem(&e).is_some());
        let mut flash = effect(EffectKind::Flash, None);
        flash.options.insert("color".into(), "red".into());
        assert!(effect_problem(&flash).is_some());
        let mut filter = effect(EffectKind::Filter, None);
        filter
            .options
            .insert("look".into(), "../../lut.cube".into());
        assert!(effect_problem(&filter).is_some());
        let mut unknown = effect(EffectKind::Vignette, None);
        unknown
            .params
            .insert("evil".into(), Animatable::Static(0.0));
        assert!(effect_problem(&unknown).is_some());
    }
}
