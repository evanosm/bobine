//! `apply_preset` (0.6-E) : Bob nomme un préréglage de motion design et les clips visés ; la
//! transaction est construite ICI, en Rust, comme `cut_list`. Quelques dizaines de tokens en
//! sortie au lieu de dizaines de keyframes écrites à la main.
//!
//! Une seule source de vérité avec l'interface : les fichiers `presets/*.json` à la racine du
//! dépôt (lus aussi par `ui/src/project/animationPresets.ts`, `cameraPresets.ts`,
//! `groupPresets.ts`). Les calculs reprennent ceux du TS pas à pas (mêmes arrondis, même bruit
//! à graine fixe) : les valeurs de référence communes sont dans `presets/reference.json`,
//! testées des deux côtés.
//!
//! Préréglages :
//! - animation (`animations.json`) : entrées, sorties, emphases, sur n'importe quel calque ;
//! - caméra (`camera.json`, préfixe `camera.`) : sur un clip caméra (ou un autre calque) ;
//!   sans clip, la caméra de la séquence, ajoutée si elle n'existe pas ;
//! - groupe (`groups.json`, préfixe `group.`) : les clips deviennent un groupe rangé avec son
//!   fond (bouton, étiquette…), plus `group.row` et `group.column` sans fond ;
//! - propres à Bob : `draw` (tracé progressif des formes, « dessine le logo ») et
//!   `cascade_letters` / `cascade_words` (texte révélé lettre par lettre ou mot par mot).

use crate::llm::ToolDef;
use editor_core::graphics::TextSource;
use editor_core::model::{
    Animatable, Clip, ClipSource, Easing, Keyframe, Project, Sequence, TrackKind, Vec2,
};
use editor_core::speed::Speed;
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Nom de l'outil.
pub const APPLY_PRESET: &str = "apply_preset";

const ANIMATIONS_JSON: &str = include_str!("../../../presets/animations.json");
const CAMERA_JSON: &str = include_str!("../../../presets/camera.json");
const GROUPS_JSON: &str = include_str!("../../../presets/groups.json");

/// Plafond de clés par propriété (caméra à main sur un long clip), comme `MAX_NOISE_KEYS` en TS.
const MAX_NOISE_KEYS: usize = 600;
/// Délai entre deux lettres ou deux mots d'une cascade de texte (`DEFAULT_ANIMATION` du TS).
const CASCADE_DELAY_S: f64 = 0.08;
/// Durée du tracé progressif par défaut.
const DRAW_S: f64 = 1.0;
/// Clips visés au plus par un appel.
const MAX_CLIPS: usize = 50;

// ---------------------------------------------------------------------------------------
// Arithmétique de JavaScript (les mêmes nombres que l'interface)
// ---------------------------------------------------------------------------------------

/// `Math.round` : arrondi vers +∞ aux demis (Rust `round` s'éloigne de zéro : -2,5 → -3).
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `Number(x.toFixed(digits))`. Un vrai demi exact (rare : 0,125 à 2 décimales) s'arrondit au
/// pair ici et au-dessus en JS ; jamais vu sur des valeurs tirées au hasard.
fn to_fixed(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

/// Un `f32` du modèle tel que le lit l'interface : sa plus courte écriture décimale (le JSON),
/// pas sa valeur binaire exacte (`0.1f32 as f64` = 0,100000001…).
fn js(x: f32) -> f64 {
    x.to_string().parse().unwrap_or(f64::from(x))
}

fn js_vec(v: Vec2) -> (f64, f64) {
    (js(v.x), js(v.y))
}

/// Générateur à graine fixe (mulberry32), comme `seeded` de `cameraPresets.ts` : nombres dans
/// [0, 1). Les opérations 32 bits « wrapping » de Rust sont celles de `Math.imul` et `>>> 0`.
pub fn seeded(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

// ---------------------------------------------------------------------------------------
// Fichiers de préréglages
// ---------------------------------------------------------------------------------------

/// Une valeur de préréglage : un nombre, ou un décalage `{x, y}`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged)]
enum PresetValue {
    Number(f64),
    Point { x: f64, y: f64 },
}

#[derive(Debug, Clone, Deserialize)]
struct PresetKey {
    prop: String,
    at: f64,
    value: PresetValue,
    easing: Easing,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnimationPreset {
    pub id: String,
    /// `entry`, `exit` ou `emphasis`.
    pub kind: String,
    /// Durée par défaut, en secondes.
    pub duration: f64,
    keys: Vec<PresetKey>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct Noise {
    seed: u32,
    rate: f64,
    position: f64,
    rotation: f64,
    decay: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CameraPreset {
    pub id: String,
    /// `clip` (tout le clip) ou `playhead` (`duration` secondes à un instant).
    pub window: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    keys: Vec<PresetKey>,
    #[serde(default)]
    noise: Option<Noise>,
}

#[derive(Debug, Clone, Deserialize)]
struct GroupPadding {
    h: f64,
    v: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct GroupLayout {
    direction: Option<String>,
    align_cross: Option<String>,
    gap: Option<f64>,
    padding: Option<GroupPadding>,
}

#[derive(Debug, Clone, Deserialize)]
struct GroupBackgroundRecipe {
    color: String,
    radius: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GroupPreset {
    pub id: String,
    layout: GroupLayout,
    background: Option<GroupBackgroundRecipe>,
}

const ANIMATION_PROPS: [&str; 5] = ["opacity", "scale", "position", "rotation", "scale_xy"];

fn vector_prop(prop: &str) -> bool {
    prop == "position" || prop == "scale_xy"
}

/// Une clé valide (même contrôle que `parseKey` en TS) : `at` dans [0, 1], valeur du bon type.
fn key_ok(key: &PresetKey, props: &[&str]) -> bool {
    let vector = matches!(key.value, PresetValue::Point { .. });
    props.contains(&key.prop.as_str())
        && (0.0..=1.0).contains(&key.at)
        && vector == vector_prop(&key.prop)
}

/// Les préréglages valides d'un fichier `{version: 1, presets: […]}` ; un préréglage mal formé
/// est écarté, comme côté interface.
fn parse_list<T: for<'de> Deserialize<'de>>(json: &str, ok: impl Fn(&T) -> bool) -> Vec<T> {
    let file: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    if file["version"] != 1 {
        return Vec::new();
    }
    file["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| serde_json::from_value::<T>(p.clone()).ok())
        .filter(|p| ok(p))
        .collect()
}

pub fn animation_presets() -> &'static [AnimationPreset] {
    static PRESETS: OnceLock<Vec<AnimationPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        parse_list(ANIMATIONS_JSON, |p: &AnimationPreset| {
            ["entry", "exit", "emphasis"].contains(&p.kind.as_str())
                && p.duration > 0.0
                && !p.keys.is_empty()
                && p.keys.iter().all(|k| key_ok(k, &ANIMATION_PROPS))
        })
    })
}

pub fn camera_presets() -> &'static [CameraPreset] {
    static PRESETS: OnceLock<Vec<CameraPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        parse_list(CAMERA_JSON, |p: &CameraPreset| {
            let window_ok = p.window == "clip" || (p.window == "playhead" && p.duration > 0.0);
            let noise_ok = p
                .noise
                .is_none_or(|n| n.rate > 0.0 && n.rate <= 60.0 && n.position.is_finite());
            window_ok
                && noise_ok
                && (!p.keys.is_empty() || p.noise.is_some())
                && p.keys
                    .iter()
                    .all(|k| key_ok(k, &["position", "scale", "rotation"]))
        })
    })
}

pub fn group_presets() -> &'static [GroupPreset] {
    static PRESETS: OnceLock<Vec<GroupPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| parse_list(GROUPS_JSON, |_: &GroupPreset| true))
}

/// Tous les noms que Bob peut donner, dans l'ordre des fichiers (déterministe : le prompt en
/// cache n'en dépend pas d'une demande à l'autre).
pub fn preset_names() -> Vec<String> {
    let mut names: Vec<String> = animation_presets().iter().map(|p| p.id.clone()).collect();
    names.extend(["draw", "blur_fill", "cascade_letters", "cascade_words"].map(String::from));
    names.extend(camera_presets().iter().map(|p| format!("camera.{}", p.id)));
    names.extend(group_presets().iter().map(|p| format!("group.{}", p.id)));
    names.extend(["group.row", "group.column"].map(String::from));
    names.extend(crate::layouts::NAMES.map(|n| format!("layout.{n}")));
    names.push("layout.reframe".into());
    names.push("track".into());
    names.push("title.hook".into());
    names.push("svg.decompose".into());
    names
}

// ---------------------------------------------------------------------------------------
// Outil
// ---------------------------------------------------------------------------------------

/// Les ids d'une liste, séparés par des virgules.
fn joined<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    ids.collect::<Vec<_>>().join(", ")
}

/// Entrées et sorties en une ligne quand elles vont par paires (`fade_in` / `fade_out`), sinon
/// en deux listes. Calculé depuis le fichier : la description suit les préréglages.
fn entries_and_exits() -> String {
    let ids = |kind: &str, suffix: &str| -> Vec<String> {
        animation_presets()
            .iter()
            .filter(|p| p.kind == kind)
            .map(|p| p.id.strip_suffix(suffix).unwrap_or(&p.id).to_string())
            .collect()
    };
    let (entries, exits) = (ids("entry", "_in"), ids("exit", "_out"));
    if entries == exits {
        format!("entry `<x>_in`, exit `<x>_out`, x: {}", entries.join(", "))
    } else {
        let all = |kind: &str| {
            joined(
                animation_presets()
                    .iter()
                    .filter(|p| p.kind == kind)
                    .map(|p| p.id.as_str()),
            )
        };
        format!("entry {}; exit {}", all("entry"), all("exit"))
    }
}

pub fn tool_definition() -> ToolDef {
    let emphasis = joined(
        animation_presets()
            .iter()
            .filter(|p| p.kind == "emphasis")
            .map(|p| p.id.as_str()),
    );
    let cameras = joined(camera_presets().iter().map(|p| p.id.as_str()));
    let groups = joined(group_presets().iter().map(|p| p.id.as_str()));
    ToolDef {
        name: APPLY_PRESET.into(),
        description: format!(
            "Motion design presets, built by Bobine on `clips`, shown like `propose_transaction`. \
            {}; emphasis {emphasis}; `draw` (shapes draw their outline); `cascade_letters`, \
            `cascade_words` (a text); `blur_fill` (blurred copy behind a video that does not fill \
            the frame); `camera.` {cameras} (no clips: the sequence camera); `group.` {groups}, row, \
            column (clips become one laid-out group); `layout.` {} (clips top to bottom or left to \
            right, each fills its cell edge to edge; `gap` = divider px; reframe follows the face); \
            `brand.{}` (kit); `track` (one video clip: follows `layout.region` at `at_f`, makes an \
            animated null); `title.hook` (THE hook title: `layout.text`, readable card placed and \
            timed by Bobine); `svg.decompose` (one whole SVG clip becomes one clip per layer under a \
            null, before `draw` or animating its parts).",
            entries_and_exits(),
            [&crate::layouts::NAMES[..], &["reframe"]]
                .concat()
                .join(", "),
            crate::brand::NAMES.join("|")
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "preset": {"type": "string"},
                "clips": {"type": "array", "items": {"type": "string"},
                    "description": "A group or null = its children."},
                "at_f": {"type": "array", "items": {"type": "integer"},
                    "description": "Frames of an emphasis or short camera move (default: playhead)."},
                "duration_s": {"type": "number"},
                "stagger_f": {"type": "integer", "description": "Cascade: frames between clips."},
                "gap": {"type": "number"},
                "align": {"type": "string"},
                "layout": {"type": "object", "description": "split (first cell share), line \
                    (divider color), regions ([x, y, w, h] source fractions per clip, null = all; facecam: one stream \
                    clip is enough, camera found by face analysis), mics (reframe: \
                    audio clips, left to right), region (track: [x, y, w, h] frame fractions), text (title.hook)."},
                "commands": {"type": "array", "items": {"type": "object"},
                    "description": "Run first (e.g. AddTextClip)."}
            },
            "required": ["label", "preset"]
        }),
    }
}

/// Ce que Bob demande, lu dans l'entrée de l'outil.
struct Ask {
    preset: String,
    clips: Vec<String>,
    /// Instants de la séquence (flicks).
    at: Vec<Flicks>,
    seconds: Option<f64>,
    stagger: Flicks,
    gap: Option<f64>,
    align: Option<String>,
}

fn read_ask(sequence: &Sequence, input: &Value, playhead: Flicks) -> Result<Ask, String> {
    let fps = sequence.fps;
    let preset = input
        .get("preset")
        .and_then(Value::as_str)
        .ok_or("`preset` is missing")?
        .to_string();
    let clips: Vec<String> = input
        .get("clips")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect();
    if clips.len() > MAX_CLIPS {
        return Err(format!("at most {MAX_CLIPS} clips per call"));
    }
    let mut at: Vec<Flicks> = input
        .get("at_f")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .map(|f| Flicks::from_frame(f, fps))
        .collect();
    if at.is_empty() {
        at.push(playhead);
    }
    let seconds = input.get("duration_s").and_then(Value::as_f64);
    if seconds.is_some_and(|s| !(s > 0.0 && s <= 600.0)) {
        return Err("`duration_s` must be between 0 and 600".into());
    }
    let stagger = input
        .get("stagger_f")
        .and_then(Value::as_i64)
        .map_or(Flicks(0), |f| Flicks::from_frame(f.clamp(-600, 600), fps));
    Ok(Ask {
        preset,
        clips,
        at,
        seconds,
        stagger,
        gap: input.get("gap").and_then(Value::as_f64),
        align: input
            .get("align")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn find_clip<'a>(sequence: &'a Sequence, id: &str) -> Option<(usize, &'a Clip)> {
    sequence
        .tracks
        .iter()
        .enumerate()
        .find_map(|(i, t)| t.clips.iter().find(|c| c.id.0 == id).map(|c| (i, c)))
}

/// Les enfants d'un groupe ou d'un nul, dans l'ordre de la mise en page (sinon de haut en bas).
fn children<'a>(sequence: &'a Sequence, parent: &str) -> Vec<&'a Clip> {
    let mut found: Vec<(u32, usize, &Clip)> = sequence
        .tracks
        .iter()
        .enumerate()
        .flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)))
        .filter(|(_, c)| c.props.parent.as_ref().is_some_and(|p| p.0 == parent))
        .map(|(i, c)| {
            (
                c.props.layout_item.as_ref().map_or(u32::MAX, |l| l.order),
                i,
                c,
            )
        })
        .collect();
    found.sort_by_key(|(order, track, c)| (*order, *track, c.timeline_start));
    found.into_iter().map(|(_, _, c)| c).collect()
}

/// Les clips visés : un groupe ou un nul cède la place à ses enfants (pour `draw`, aux formes
/// de ses enfants, sur deux niveaux : un SVG décomposé = un nul, des formes).
fn targets<'a>(sequence: &'a Sequence, ids: &[String]) -> Result<Vec<&'a Clip>, String> {
    let mut out: Vec<&Clip> = Vec::new();
    for id in ids {
        let (_, clip) = find_clip(sequence, id).ok_or_else(|| format!("unknown clip `{id}`"))?;
        if matches!(clip.source, ClipSource::Null | ClipSource::Group(_)) {
            for child in children(sequence, id) {
                if matches!(child.source, ClipSource::Null | ClipSource::Group(_)) {
                    out.extend(children(sequence, &child.id.0));
                } else {
                    out.push(child);
                }
            }
        } else {
            out.push(clip);
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|c| seen.insert(c.id.0.clone()));
    Ok(out)
}

/// La transaction d'un préréglage : `(label, commandes, texte pour Bob)`. `ids` : préfixe des
/// ids créés (caméra, groupe, pistes) ; `playhead` : tête de lecture (instant par défaut).
pub fn build(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
) -> Result<(String, Vec<Value>, String), String> {
    build_seen(
        project,
        input,
        id_prefix,
        playhead,
        &|_, _| Err("faces are not measured here".into()),
        &|_| None,
    )
}

/// `build` avec les visages mesurés de chaque média (`layout.reframe`), donnés par l'hôte.
pub fn build_seen(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
    faces: &crate::faces::FacesOf<'_>,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(String, Vec<Value>, String), String> {
    // `commands` d'abord (un titre ajouté, puis animé) : le préréglage se calcule après eux.
    let before: Vec<Value> = input
        .get("commands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let applied;
    let project = if before.is_empty() {
        project
    } else {
        applied = apply_json(project, &before)?;
        &applied
    };
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, commands, text) =
        build_on(project, sequence, input, id_prefix, playhead, faces, levels)?;
    Ok((label, [before, commands].concat(), text))
}

fn build_on(
    project: &Project,
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
    faces: &crate::faces::FacesOf<'_>,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(String, Vec<Value>, String), String> {
    let ask = read_ask(sequence, input, playhead)?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or(&ask.preset)
        .to_string();
    let name = ask.preset.as_str();
    if name == "layout.reframe" {
        let (commands, text) = reframe_build(project, sequence, &ask, input, faces, levels)?;
        return Ok((label, commands, text));
    }
    if name == "layout.facecam" {
        let (commands, text) = facecam_build(project, sequence, &ask, input, faces, id_prefix)?;
        return Ok((label, commands, text));
    }
    if name == "title.hook" {
        // Au début de la séquence sauf `at_f` donné (jamais la tête de lecture par défaut).
        let at = input
            .get("at_f")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .map_or(Flicks::ZERO, |f| Flicks::from_frame(f, sequence.fps));
        let text = input
            .get("layout")
            .and_then(|l| l.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let commands = crate::titles::hook(sequence, text, at, ask.seconds, id_prefix)?;
        let text = format!(
            "Valid. Shown to the user as a preview: `title.hook`, {} command(s).",
            commands.len()
        );
        return Ok((label, commands, text));
    }
    let commands = if let Some(id) = name.strip_prefix("camera.") {
        let preset = camera_presets()
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| unknown(name))?;
        camera_build(project, sequence, preset, &ask, id_prefix)?
    } else if let Some(id) = name.strip_prefix("group.") {
        group_build(sequence, id, &ask, id_prefix)?
    } else if let Some(id) = name.strip_prefix("layout.") {
        let clips = targets(sequence, &ask.clips)?;
        let options = input.get("layout").cloned().unwrap_or(Value::Null);
        crate::layouts::build(project, sequence, id, &clips, &options, ask.gap, id_prefix)?
    } else {
        let clips = targets(sequence, &ask.clips)?;
        if clips.is_empty() {
            return Err("`clips` is empty: name the clips to animate".into());
        }
        let shapes = matches!(name, "draw");
        let mut commands = Vec::new();
        let count = clips.len() as i64;
        for (n, clip) in clips.iter().enumerate() {
            let shift = Flicks(ask.stagger.0 * n as i64);
            let rel = |t: Flicks| Flicks(t.0 - clip.timeline_start.0);
            match name {
                "draw" => {
                    if matches!(clip.source, ClipSource::Shape(_)) {
                        commands.extend(draw_commands(clip, sequence, ask.seconds, shift));
                    }
                }
                "blur_fill" => {
                    if let Some((track_index, _)) = find_clip(sequence, &clip.id.0) {
                        let id = format!("{id_prefix}-blur{n}");
                        commands.extend(blur_fill_commands(
                            project,
                            sequence,
                            clip,
                            track_index,
                            &id,
                        ));
                    }
                }
                "cascade_letters" | "cascade_words" => {
                    commands.extend(cascade_commands(clip, sequence, name, ask.seconds, shift)?);
                }
                _ => {
                    let preset = animation_presets()
                        .iter()
                        .find(|p| p.id == name)
                        .ok_or_else(|| unknown(name))?;
                    // Une sortie en cascade : la première s'en va la première.
                    let shift = if preset.kind == "exit" {
                        Flicks(-ask.stagger.0 * (count - 1 - n as i64))
                    } else {
                        shift
                    };
                    // Une emphase par instant ; une entrée ou une sortie ne se pose qu'une fois.
                    let times = if preset.kind == "emphasis" {
                        &ask.at[..]
                    } else {
                        &ask.at[..1]
                    };
                    for at in times {
                        commands.extend(animation_commands(
                            clip,
                            preset,
                            sequence,
                            ask.seconds,
                            Some(rel(*at).0 as f64),
                            shift,
                        ));
                    }
                }
            }
        }
        if name == "blur_fill" && commands.is_empty() {
            return Err(
                "`blur_fill` needs media clips at normal speed that do not already \
                fill the frame (a vertical video in a horizontal sequence, or the reverse)."
                    .into(),
            );
        }
        if shapes && commands.is_empty() {
            return Err(
                "`draw` needs shape clips (a decomposed SVG: its null or its shapes). \
                An SVG still in one piece is first split by `svg.decompose`."
                    .into(),
            );
        }
        commands
    };
    let text = format!(
        "Valid. Shown to the user as a preview: `{name}`, {} command(s).",
        commands.len()
    );
    Ok((label, commands, text))
}

/// `layout.reframe` : chaque clip vidéo de `clips` suit le visage (`reframe.rs`), d'après les
/// visages de son média mesurés en local par l'hôte. `layout.follow` : auto, main ou speaker.
fn reframe_build(
    project: &Project,
    sequence: &Sequence,
    ask: &Ask,
    input: &Value,
    faces: &crate::faces::FacesOf<'_>,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(Vec<Value>, String), String> {
    let clips = targets(sequence, &ask.clips)?;
    if clips.is_empty() {
        return Err("`clips` is empty: name the video clips to reframe".into());
    }
    let mode = crate::reframe::follow_mode(
        input
            .get("layout")
            .and_then(|l| l.get("follow"))
            .and_then(Value::as_str),
    )?;
    // Un micro par personne (`layout.mics`, clips audio de gauche à droite de l'image) : les
    // tours de parole décident qui suivre ; sans eux (ou avec un seul micro), les lèvres.
    let mics: Vec<String> = input
        .get("layout")
        .and_then(|l| l.get("mics"))
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let voice = crate::speakers::voice_of(sequence, &mics, levels)?;
    let mut commands = Vec::new();
    let mut lines = Vec::new();
    let several = clips.len() > 1;
    for clip in clips {
        let media = clip
            .media()
            .ok_or_else(|| format!("clip `{}` is not a video", clip.id.0))?;
        // Seule la matière du clip est analysée (une seconde de marge de chaque côté), jamais
        // tout le média : 45 min de podcast prenaient 5 min 30.
        let (from, to) = clip.material_range();
        let margin = Flicks::from_seconds(1);
        let range = ((from - margin).max(Flicks::ZERO), to + margin);
        let measured =
            faces(&media.0, range).map_err(|e| format!("faces of clip `{}`: {e}", clip.id.0))?;
        let (built, summary) =
            match crate::reframe::build(sequence, project, clip, &measured, mode, voice.as_ref()) {
                Ok(done) => done,
                // Un clip sans visage reste tel quel (cadrage centré) : les autres sont recadrés.
                Err(e) if e.contains("no face found") && several => {
                    lines.push(format!(
                        "`{}`: no face found, left as it is (centered)",
                        clip.id.0
                    ));
                    continue;
                }
                Err(e) => return Err(e),
            };
        commands.extend(built);
        lines.push(format!(
            "`{}`: {} person(s) followed, {} cut(s), {} move(s)",
            clip.id.0, summary.people, summary.cuts, summary.moves
        ));
    }
    if commands.is_empty() {
        return Err(format!(
            "no face found in any clip: nothing to follow ({})",
            lines.join("; ")
        ));
    }
    let text = format!(
        "Valid. Shown to the user as a preview: `layout.reframe`, {} command(s). {}{}.",
        commands.len(),
        lines.join("; "),
        if voice.is_some() {
            " (speaker by voice when the mics match the people on screen, else by lips)"
        } else {
            ""
        }
    );
    Ok((commands, text))
}

fn unknown(name: &str) -> String {
    format!(
        "unknown preset `{name}`; presets: {}",
        preset_names().join(", ")
    )
}

fn key_command(clip: &Clip, prop: &str, time: f64, value: Value, easing: &Value) -> Value {
    json!({"type": "SetKeyframe", "clip": clip.id.0, "prop": prop, "time": time as i64,
        "value": integral(value), "easing": easing})
}

/// Un nombre entier écrit sans décimale (`100`, pas `100.0`), comme le JSON de l'interface.
fn integral(value: Value) -> Value {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.fract() == 0.0 && x.abs() < 9e15 => json!(x as i64),
            _ => Value::Number(n),
        },
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, integral(v))).collect())
        }
        other => other,
    }
}

/// Une courbe en JSON, ses nombres écrits comme dans le fichier (`0.2`, pas `0.200000003`).
fn easing_json(easing: Easing) -> Value {
    match serde_json::to_value(easing).unwrap_or(Value::Null) {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| match v.as_f64() {
                    Some(x) => (k, integral(json!(js(x as f32)))),
                    None => (k, v),
                })
                .collect(),
        ),
        other => other,
    }
}

fn remove_command(clip: &Clip, prop: &str, time: Flicks) -> Value {
    json!({"type": "RemoveKeyframe", "clip": clip.id.0, "prop": prop, "time": time.0})
}

// ---------------------------------------------------------------------------------------
// Animation (`animationPresets.ts`, `presetCommands`)
// ---------------------------------------------------------------------------------------

/// Une animation de nombres ou de `Vec2`, lue dans le clip.
#[derive(Clone)]
enum Anim {
    Number(Animatable<f32>),
    Vec(Animatable<Vec2>),
}

fn anim_of(clip: &Clip, prop: &str) -> Anim {
    let t = &clip.props.transform;
    match prop {
        "opacity" => Anim::Number(clip.props.opacity.clone()),
        "scale" => Anim::Number(t.scale.clone()),
        "rotation" => Anim::Number(t.rotation.clone()),
        "position" => Anim::Vec(t.position.clone()),
        _ => Anim::Vec(t.scale_xy.clone()),
    }
}

fn key_times(anim: &Anim) -> Vec<Flicks> {
    match anim {
        Anim::Number(Animatable::Keyframed(k)) => k.iter().map(|k| k.time).collect(),
        Anim::Vec(Animatable::Keyframed(k)) => k.iter().map(|k| k.time).collect(),
        _ => Vec::new(),
    }
}

/// Sans les keyframes de la fenêtre ; si rien ne reste, la valeur posée vient de la fenêtre
/// (`cleaned` en TS) : une entrée finit sur elle, une sortie ou une emphase en part.
fn cleaned_keys<T: Clone>(
    keys: &[Keyframe<T>],
    inside: impl Fn(Flicks) -> bool,
    entry: bool,
) -> Animatable<T> {
    let kept: Vec<Keyframe<T>> = keys.iter().filter(|k| !inside(k.time)).cloned().collect();
    if !kept.is_empty() {
        return Animatable::Keyframed(kept);
    }
    let removed: Vec<&Keyframe<T>> = keys.iter().filter(|k| inside(k.time)).collect();
    let rest = if entry {
        removed.last()
    } else {
        removed.first()
    };
    match rest {
        Some(k) => Animatable::Static(k.value.clone()),
        None => Animatable::Keyframed(keys.to_vec()),
    }
}

fn cleaned(anim: &Anim, from: f64, to: f64, entry: bool) -> Anim {
    let inside = |t: Flicks| (t.0 as f64) >= from && (t.0 as f64) <= to;
    match anim {
        Anim::Number(Animatable::Keyframed(k)) => Anim::Number(cleaned_keys(k, inside, entry)),
        Anim::Vec(Animatable::Keyframed(k)) => Anim::Vec(cleaned_keys(k, inside, entry)),
        other => other.clone(),
    }
}

/// Fenêtre `(from, to)` en flicks relatifs au clip, comme `presetWindow` (TS), décalée de
/// `shift` pour une cascade (bornée au clip).
fn animation_window(
    clip: &Clip,
    preset: &AnimationPreset,
    seconds: f64,
    playhead: Option<f64>,
    shift: Flicks,
) -> (f64, f64) {
    let duration = clip.duration.0 as f64;
    let length = js_round(seconds * FLICKS_PER_SECOND as f64).min(duration);
    let (from, to) = match preset.kind.as_str() {
        "entry" => (0.0, length),
        "exit" => (duration - length, duration),
        _ => {
            let inside = playhead.filter(|p| *p >= 0.0 && *p <= duration);
            let center = inside.unwrap_or(duration / 2.0);
            let from = (center - length / 2.0).max(0.0).min(duration - length);
            (from, from + length)
        }
    };
    let delta = (shift.0 as f64).clamp(-from, duration - to);
    (from + delta, to + delta)
}

/// Commandes d'un préréglage d'animation sur un clip (`presetCommands` du TS) : retire les
/// keyframes déjà posées dans la fenêtre sur les propriétés de mouvement, puis pose les siennes,
/// alignées sur les images de la séquence.
pub fn animation_commands(
    clip: &Clip,
    preset: &AnimationPreset,
    sequence: &Sequence,
    seconds: Option<f64>,
    playhead: Option<f64>,
    shift: Flicks,
) -> Vec<Value> {
    let seconds = seconds.unwrap_or(preset.duration);
    let (from, to) = animation_window(clip, preset, seconds, playhead, shift);
    let fps = sequence.fps;
    let duration = clip.duration.0 as f64;
    let frame = js_round(FLICKS_PER_SECOND as f64 * f64::from(fps.den) / f64::from(fps.num));
    let snap = |t: f64| (js_round(t / frame) * frame).max(0.0).min(duration);
    let unit = f64::from(sequence.width.min(sequence.height));
    let entry = preset.kind == "entry";
    let mut commands = Vec::new();
    for prop in ANIMATION_PROPS {
        for time in key_times(&anim_of(clip, prop)) {
            if (time.0 as f64) >= from && (time.0 as f64) <= to {
                commands.push(remove_command(clip, prop, time));
            }
        }
    }
    let rest_at = Flicks(js_round(if entry { to } else { from }) as i64);
    let mut seen = Vec::new();
    for key in &preset.keys {
        let time = snap(from + (to - from) * key.at);
        if seen.contains(&(key.prop.as_str(), time as i64)) {
            continue;
        }
        seen.push((key.prop.as_str(), time as i64));
        let base = cleaned(&anim_of(clip, &key.prop), from, to, entry);
        let value = match (base, key.value) {
            (Anim::Vec(anim), PresetValue::Point { x, y }) => {
                let (px, py) = js_vec(anim.value_at(rest_at));
                if key.prop == "position" {
                    json!({"x": js_round(px + x * unit), "y": js_round(py + y * unit)})
                } else {
                    json!({"x": px * x, "y": py * y})
                }
            }
            (Anim::Number(anim), PresetValue::Number(v)) => {
                let p = js(anim.value_at(rest_at));
                match key.prop.as_str() {
                    "rotation" => json!(p + v),
                    "opacity" => json!((p * v).clamp(0.0, 1.0)),
                    _ => json!(p * v),
                }
            }
            // Écarté au chargement (`key_ok`).
            _ => continue,
        };
        let easing = easing_json(key.easing);
        commands.push(key_command(clip, &key.prop, time, value, &easing));
    }
    commands
}

// ---------------------------------------------------------------------------------------
// Caméra (`cameraPresets.ts`)
// ---------------------------------------------------------------------------------------

/// Fenêtre `(start, end)` en flicks relatifs au clip, bornée aux images (`presetWindow`).
fn camera_window(
    preset: &CameraPreset,
    clip: &Clip,
    playhead: f64,
    fps: (u32, u32),
    seconds: Option<f64>,
) -> (f64, f64) {
    let frame = FLICKS_PER_SECOND as f64 * f64::from(fps.1) / f64::from(fps.0);
    let snap = |t: f64| js_round(js_round(t / frame) * frame);
    let duration = clip.duration.0 as f64;
    if preset.window == "clip" {
        return (0.0, snap(duration - frame));
    }
    let length = snap(seconds.unwrap_or(preset.duration) * FLICKS_PER_SECOND as f64).min(duration);
    let local = (playhead - clip.timeline_start.0 as f64)
        .max(0.0)
        .min(duration);
    let start = snap(local).min(snap(duration - frame) - length).max(0.0);
    (start, (start + length).min(snap(duration - frame)))
}

/// Une clé de caméra : propriété, instant (flicks relatifs au clip), valeur, courbe.
struct CameraKey {
    prop: &'static str,
    time: f64,
    value: Value,
    easing: Easing,
}

fn camera_prop(prop: &str) -> &'static str {
    match prop {
        "position" => "position",
        "scale" => "scale",
        _ => "rotation",
    }
}

/// Clés d'un préréglage (`presetKeys`) : une par instant et par propriété, la dernière gagne.
fn camera_keys(
    preset: &CameraPreset,
    clip: &Clip,
    window: (f64, f64),
    short_side: f64,
    fps: (u32, u32),
) -> Vec<CameraKey> {
    let t = &clip.props.transform;
    let at = Flicks(window.0 as i64);
    let (bx, by) = js_vec(t.position.value_at(at));
    let scale = js(t.scale.value_at(at));
    let rotation = js(t.rotation.value_at(at));
    let frame = FLICKS_PER_SECOND as f64 * f64::from(fps.1) / f64::from(fps.0);
    let span = window.1 - window.0;
    let mut keys: Vec<CameraKey> = preset
        .keys
        .iter()
        .map(|k| {
            let value = match (k.prop.as_str(), k.value) {
                ("position", PresetValue::Point { x, y }) => {
                    json!({"x": js_round(bx + x * short_side), "y": js_round(by + y * short_side)})
                }
                ("scale", PresetValue::Number(n)) => json!(to_fixed(scale * n, 4)),
                (_, PresetValue::Number(n)) => json!(to_fixed(rotation + n, 2)),
                (_, PresetValue::Point { .. }) => json!(to_fixed(rotation, 2)),
            };
            CameraKey {
                prop: camera_prop(&k.prop),
                time: window.0 + js_round(js_round(span * k.at / frame) * frame),
                value,
                easing: k.easing,
            }
        })
        .collect();
    if let Some(noise) = preset.noise {
        let mut random = seeded(noise.seed);
        let step = frame.max(js_round(FLICKS_PER_SECOND as f64 / noise.rate / frame) * frame);
        let count = js_round(span / step).max(1.0).min(MAX_NOISE_KEYS as f64) as usize;
        for i in 0..=count {
            let time = if i == count {
                window.1
            } else {
                window.0 + js_round(span * i as f64 / count as f64 / frame) * frame
            };
            let k = i as f64 / count as f64;
            let amount = if i == 0 || i == count {
                0.0
            } else if noise.decay {
                (1.0 - k) * (1.0 - k)
            } else {
                1.0
            };
            let dx = (random() * 2.0 - 1.0) * noise.position * short_side * amount;
            let dy = (random() * 2.0 - 1.0) * noise.position * short_side * amount;
            let dr = (random() * 2.0 - 1.0) * noise.rotation * amount;
            if noise.position > 0.0 {
                keys.push(CameraKey {
                    prop: "position",
                    time,
                    value: json!({"x": js_round(bx + dx), "y": js_round(by + dy)}),
                    easing: Easing::EaseInOut,
                });
            }
            if noise.rotation > 0.0 {
                keys.push(CameraKey {
                    prop: "rotation",
                    time,
                    value: json!(to_fixed(rotation + dr, 2)),
                    easing: Easing::EaseInOut,
                });
            }
        }
    }
    // Une clé par instant et par propriété : la dernière gagne, à la place de la première.
    let mut unique: Vec<CameraKey> = Vec::new();
    for key in keys {
        match unique
            .iter_mut()
            .find(|k| k.prop == key.prop && k.time == key.time)
        {
            Some(slot) => *slot = key,
            None => unique.push(key),
        }
    }
    unique.sort_by(|a, b| a.time.total_cmp(&b.time));
    unique
}

/// Commandes d'un préréglage de caméra sur un clip, pour chaque instant de `playheads`
/// (`cameraPresetCommands`) : les keyframes déjà posées dans la fenêtre pour les propriétés
/// touchées partent, puis les nouvelles sont posées.
pub fn camera_commands(
    preset: &CameraPreset,
    clip: &Clip,
    playheads: &[Flicks],
    sequence: &Sequence,
    seconds: Option<f64>,
) -> Vec<Value> {
    let fps = (sequence.fps.num, sequence.fps.den);
    let short = f64::from(sequence.width.min(sequence.height));
    let mut removed: Vec<Value> = Vec::new();
    let mut set: Vec<Value> = Vec::new();
    for playhead in playheads {
        let window = camera_window(preset, clip, playhead.0 as f64, fps, seconds);
        let keys = camera_keys(preset, clip, window, short, fps);
        let mut touched: Vec<&str> = Vec::new();
        for key in &keys {
            if !touched.contains(&key.prop) {
                touched.push(key.prop);
            }
        }
        for prop in touched {
            for time in key_times(&anim_of(clip, prop)) {
                let t = time.0 as f64;
                let command = remove_command(clip, prop, time);
                if t >= window.0 && t <= window.1 && !removed.contains(&command) {
                    removed.push(command);
                }
            }
        }
        for key in keys {
            let easing = easing_json(key.easing);
            let command = key_command(clip, key.prop, key.time, key.value, &easing);
            // Deux fenêtres qui se chevauchent : la dernière clé posée à un instant gagne.
            set.retain(|c| c["prop"] != command["prop"] || c["time"] != command["time"]);
            set.push(command);
        }
        if preset.window == "clip" {
            break;
        }
    }
    removed.extend(set);
    removed
}

/// La caméra qui couvre `at` (la plus haute), ou `None`.
fn camera_at(sequence: &Sequence, at: Flicks) -> Option<&Clip> {
    sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .find(|c| matches!(c.source, ClipSource::Camera) && c.timeline_start <= at && at < c.end())
}

/// `layout.facecam` en un geste (2026-12-01, banc gaming : Bob calculait le recadrage à la main
/// et la caméra sortait du cadre). Un SEUL clip suffit : Rust le duplique (la copie, muette, sur
/// une piste du haut, montre la caméra) ; sans `layout.regions[0]`, la zone de la caméra vient
/// de l'analyse des visages (`crate::layouts::facecam_region`).
fn facecam_build(
    project: &Project,
    sequence: &Sequence,
    ask: &Ask,
    input: &Value,
    faces: &crate::faces::FacesOf<'_>,
    id_prefix: &str,
) -> Result<(Vec<Value>, String), String> {
    let clips = targets(sequence, &ask.clips)?;
    let mut options = input.get("layout").cloned().unwrap_or(json!({}));
    if !options.is_object() {
        options = json!({});
    }
    let mut commands: Vec<Value> = Vec::new();
    let mut notes = Vec::new();
    let (cam_id, game_id) = match clips.as_slice() {
        [game] => {
            let cam = format!("{id_prefix}-cam");
            let track = format!("{id_prefix}-camtrack");
            commands.push(json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0}));
            commands.push(
                json!({"type": "DuplicateClip", "clip": game.id.0, "new_id": cam,
                "at": game.timeline_start.0, "track": track}),
            );
            // La copie ne garde pas de son : le son reste celui du clip d'origine.
            let after = apply_json(project, &commands)?;
            let seq = after.active().ok_or("no active sequence")?;
            let link = find_clip(seq, &cam).and_then(|(_, c)| c.link.clone());
            let sounds: Vec<String> = seq
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Audio)
                .flat_map(|t| t.clips.iter())
                .filter(|c| link.is_some() && c.link == link)
                .map(|c| c.id.0.clone())
                .collect();
            if !sounds.is_empty() {
                let mut unlinked = vec![cam.clone()];
                unlinked.extend(sounds.iter().cloned());
                commands.push(json!({"type": "UnlinkClips", "clips": unlinked}));
                commands.push(json!({"type": "DeleteClips", "clips": sounds, "ripple": false}));
            }
            (cam, game.id.0.clone())
        }
        [cam, game] => (cam.id.0.clone(), game.id.0.clone()),
        _ => return Err("`layout.facecam`: one clip (the stream) or two (camera, game)".into()),
    };
    let has_region = options
        .get("regions")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .is_some_and(|r| !r.is_null());
    if !has_region {
        let cam_clip = find_clip(sequence, &game_id).map(|(_, c)| c.clone());
        let region = cam_clip.as_ref().and_then(|clip| {
            let media = clip.media()?;
            let seen = faces(&media.0, clip.material_range()).ok()?;
            crate::layouts::facecam_region(&seen)
        });
        match region {
            Some(r) => {
                options["regions"] = json!([r, null]);
                notes.push(format!(
                    "camera found by face analysis at x {:.2}, y {:.2}, w {:.2}, h {:.2} of the source",
                    r[0], r[1], r[2], r[3]
                ));
            }
            None => {
                return Err("`layout.facecam`: no steady small face found; give \
                    `layout.regions` [[x, y, w, h], null] (fractions of the source) for the camera"
                    .into());
            }
        }
    }
    let after = if commands.is_empty() {
        project.clone()
    } else {
        apply_json(project, &commands)?
    };
    let seq = after.active().ok_or("no active sequence")?;
    let cam = find_clip(seq, &cam_id)
        .map(|(_, c)| c)
        .ok_or("camera clip missing")?;
    let game = find_clip(seq, &game_id)
        .map(|(_, c)| c)
        .ok_or("game clip missing")?;
    commands.extend(crate::layouts::build(
        &after,
        seq,
        "facecam",
        &[cam, game],
        &options,
        ask.gap,
        id_prefix,
    )?);
    let text = format!(
        "Valid. Shown to the user as a preview: `layout.facecam`, camera on top, game below{}.",
        if notes.is_empty() {
            String::new()
        } else {
            format!(" ({})", notes.join("; "))
        }
    );
    Ok((commands, text))
}
/// Applique des commandes JSON (temps en flicks) à une copie du projet.
fn apply_json(project: &Project, commands: &[Value]) -> Result<Project, String> {
    let commands = crate::commands::decode(
        commands,
        project
            .active()
            .map_or(editor_core::Rational::new_unchecked(30, 1), |s| s.fps),
    )?;
    let transaction = Transaction {
        label: String::new(),
        origin: Origin::Ai,
        commands,
    };
    apply_transaction(project, &transaction)
        .map(|applied| applied.project)
        .map_err(|e| format!("the transaction was rejected: {e}"))
}

fn camera_build(
    project: &Project,
    sequence: &Sequence,
    preset: &CameraPreset,
    ask: &Ask,
    id_prefix: &str,
) -> Result<Vec<Value>, String> {
    let mut commands = Vec::new();
    if !ask.clips.is_empty() {
        for clip in targets(sequence, &ask.clips)? {
            commands.extend(camera_commands(
                preset,
                clip,
                &ask.at,
                sequence,
                ask.seconds,
            ));
        }
        return Ok(commands);
    }
    // Sans clip : la caméra de la séquence à chaque instant, ajoutée si aucune n'existe.
    let has_camera = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .any(|c| matches!(c.source, ClipSource::Camera));
    if !has_camera {
        let end = sequence.duration();
        if end.0 <= 0 {
            return Err("the sequence is empty: nothing to film".into());
        }
        let id = format!("{id_prefix}-camera");
        let track = format!("{id_prefix}-camera.track");
        commands.push(json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0}));
        commands.push(
            json!({"type": "AddCamera", "id": id, "track": track, "at": 0, "duration": end.0}),
        );
        // La caméra neuve, telle que le core l'a posée (sur une copie du projet).
        let added = apply_json(project, &commands)?;
        let added = added.active().ok_or("no active sequence")?;
        let (_, clip) = find_clip(added, &id).ok_or("the camera could not be added")?;
        commands.extend(camera_commands(
            preset,
            clip,
            &ask.at,
            sequence,
            ask.seconds,
        ));
        return Ok(commands);
    }
    let mut by_camera: Vec<(&Clip, Vec<Flicks>)> = Vec::new();
    for at in &ask.at {
        let camera = camera_at(sequence, *at).ok_or_else(|| {
            format!(
                "no camera at frame {}: pass the camera clip in `clips`",
                at.to_frame_nearest(sequence.fps)
            )
        })?;
        match by_camera.iter_mut().find(|(c, _)| c.id == camera.id) {
            Some((_, times)) => times.push(*at),
            None => by_camera.push((camera, vec![*at])),
        }
    }
    for (camera, times) in by_camera {
        commands.extend(camera_commands(
            preset,
            camera,
            &times,
            sequence,
            ask.seconds,
        ));
    }
    Ok(commands)
}

// ---------------------------------------------------------------------------------------
// Groupes (`groupPresets.ts`)
// ---------------------------------------------------------------------------------------

fn group_build(
    sequence: &Sequence,
    id: &str,
    ask: &Ask,
    id_prefix: &str,
) -> Result<Vec<Value>, String> {
    let recipe = match id {
        "row" | "column" => GroupPreset {
            id: id.into(),
            layout: GroupLayout {
                direction: Some(id.into()),
                ..GroupLayout::default()
            },
            background: None,
        },
        _ => group_presets()
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| unknown(&format!("group.{id}")))?,
    };
    if ask.clips.is_empty() {
        return Err(
            "`clips` is empty: name the clips to group (add texts with `commands` first)".into(),
        );
    }
    let mut lowest = 0;
    for clip in &ask.clips {
        let (track, _) =
            find_clip(sequence, clip).ok_or_else(|| format!("unknown clip `{clip}`"))?;
        lowest = lowest.max(track);
    }
    // Tailles du préréglage pour une séquence 1080 p, ramenées à sa hauteur.
    let k = f64::from(sequence.height) / 1080.0;
    let px = |v: f64| json!({"type": "static", "value": js_round(v * k)});
    let mut layout = json!({"direction": recipe.layout.direction.as_deref().unwrap_or("row")});
    if let Some(align) = ask
        .align
        .as_deref()
        .or(recipe.layout.align_cross.as_deref())
    {
        layout["align_cross"] = json!(align);
    }
    // L'écart demandé est en pixels de la séquence, celui du préréglage en 1080 p.
    if let Some(gap) = ask.gap {
        layout["gap"] = json!({"type": "static", "value": gap.max(0.0)});
    } else if let Some(gap) = recipe.layout.gap {
        layout["gap"] = px(gap);
    }
    if let Some(padding) = &recipe.layout.padding {
        layout["padding"] = json!({"top": px(padding.v), "right": px(padding.h),
            "bottom": px(padding.v), "left": px(padding.h)});
    }
    let group = format!("{id_prefix}-group");
    let track = format!("{id_prefix}-group.track");
    // La piste du groupe sous la plus basse des pistes des clips : son fond passe derrière.
    let mut commands = vec![
        json!({"type": "AddTrack", "id": track, "kind": "video", "index": lowest + 1}),
        json!({"type": "AddGroup", "id": group, "track": track, "clips": ask.clips,
            "layout": layout}),
    ];
    if let Some(background) = &recipe.background {
        commands.push(
            json!({"type": "SetGroupBackground", "group": group, "background": {
                "fill": {"type": "solid", "color": background.color},
                "stroke": null,
                "corner_radius": px(background.radius)
            }}),
        );
    }
    Ok(commands)
}

// ---------------------------------------------------------------------------------------
// Propres à Bob : tracé progressif, cascades de texte
// ---------------------------------------------------------------------------------------

/// Marge d'agrandissement du fond flou (le flou mange les bords), comme `BLEED` de `blurFill.ts`.
const BLUR_BLEED: f64 = 1.04;

/// `blur_fill` : une copie du média sous le clip (piste neuve, même plage, sans son), agrandie
/// pour couvrir le cadre et floue. Même recette que `blurFill.ts`. Vide si le clip n'est pas un
/// média à vitesse normale ou remplit déjà le cadre.
fn blur_fill_commands(
    project: &Project,
    sequence: &Sequence,
    clip: &Clip,
    track_index: usize,
    id: &str,
) -> Vec<Value> {
    let plain_speed = matches!(clip.props.speed, Speed::Constant { rate } if rate == 1.0);
    let info = clip
        .media()
        .and_then(|m| project.media.iter().find(|a| &a.id == m))
        .and_then(|a| a.info.as_ref());
    let (Some(info), true) = (info, plain_speed) else {
        return Vec::new();
    };
    if info.width == 0 || info.height == 0 {
        return Vec::new();
    }
    let ratio_w = f64::from(sequence.width) / f64::from(info.width);
    let ratio_h = f64::from(sequence.height) / f64::from(info.height);
    // Le média « ajusté » a l'échelle 1 ; couvrir le cadre = le rapport des deux ratios.
    let factor = ratio_w.max(ratio_h) / ratio_w.min(ratio_h);
    if factor < 1.01 {
        return Vec::new();
    }
    let track = format!("{id}.track");
    let mut commands =
        vec![json!({"type": "AddTrack", "id": track, "kind": "video", "index": track_index + 1})];
    // `AddClip` crée le son lié (`<id>.a1`…) sur des pistes audio LIBRES et échoue s'il n'y en a
    // pas : des pistes audio temporaires le reçoivent, puis le son et ces pistes sont retirés
    // (il doublerait celui du clip).
    let audio: Vec<String> = (1..=info.audio_streams)
        .map(|n| format!("{id}.a{n}"))
        .collect();
    let spare: Vec<String> = (1..=info.audio_streams)
        .map(|n| format!("{id}.spare{n}"))
        .collect();
    for name in &spare {
        commands.push(json!({"type": "AddTrack", "id": name, "kind": "audio"}));
    }
    commands.push(
        json!({"type": "AddClip", "id": id, "media": clip.media(), "track": track,
        "at": clip.timeline_start, "source_in": clip.source_in, "duration": clip.duration}),
    );
    if !audio.is_empty() {
        // Délié d'abord : supprimer un clip supprime ses liés, donc la copie vidéo aussi.
        commands.push(json!({"type": "UnlinkClips", "clips": [id]}));
        commands.push(json!({"type": "DeleteClips", "clips": audio, "ripple": false}));
    }
    for name in &spare {
        commands.push(json!({"type": "RemoveTrack", "track": name}));
    }
    commands.push(
        json!({"type": "SetClipProp", "clip": id, "prop": "scale", "value": factor * BLUR_BLEED}),
    );
    commands.push(
        json!({"type": "AddEffect", "clips": [id], "effect": format!("{id}.fx"),
        "kind": "gaussian_blur", "preset": "strong"}),
    );
    commands
}

/// `draw` : le contour se dessine (`trim_end` 0 → 1) au début du clip, décalé de `shift`.
fn draw_commands(
    clip: &Clip,
    sequence: &Sequence,
    seconds: Option<f64>,
    shift: Flicks,
) -> Vec<Value> {
    let fps = sequence.fps;
    let frame = Flicks::from_frame(1, fps).0.max(1);
    let snap =
        |t: i64| ((t as f64 / frame as f64).round() as i64 * frame).clamp(0, clip.duration.0);
    let length = (seconds.unwrap_or(DRAW_S) * FLICKS_PER_SECOND as f64).round() as i64;
    let start = snap(shift.0.max(0));
    let end = snap(start + length).max(start.min(clip.duration.0));
    let mut commands = Vec::new();
    if let Some(Value::Object(anim)) =
        editor_core::keyframes::anim_json(clip, &editor_core::model::PropPath::TrimEnd)
        && anim.get("type") == Some(&json!("keyframed"))
    {
        for key in anim["value"].as_array().into_iter().flatten() {
            let time = key["time"].as_i64().unwrap_or(-1);
            if (start..=end).contains(&time) {
                commands.push(remove_command(clip, "trim_end", Flicks(time)));
            }
        }
    }
    commands.push(key_command(
        clip,
        "trim_end",
        start as f64,
        json!(0),
        &json!({"type": "ease_in_out"}),
    ));
    commands.push(key_command(
        clip,
        "trim_end",
        end as f64,
        json!(1),
        &json!({"type": "linear"}),
    ));
    commands
}

/// `cascade_letters` / `cascade_words` : le texte se révèle unité par unité en glissant
/// (`animationCommands` de `textPresets.ts`, cascade d'entrée), 0,08 s par unité.
fn cascade_commands(
    clip: &Clip,
    sequence: &Sequence,
    name: &str,
    seconds: Option<f64>,
    shift: Flicks,
) -> Result<Vec<Value>, String> {
    let ClipSource::Text(text) = &clip.source else {
        return Err(format!(
            "`{name}` needs a text clip, `{}` is not one",
            clip.id
        ));
    };
    let TextSource { text, .. } = text.as_ref();
    let letters = name == "cascade_letters";
    let count = if letters {
        text.chars().filter(|c| !c.is_whitespace()).count()
    } else {
        text.split_whitespace().count()
    }
    .max(1);
    let frame = Flicks::from_frame(1, sequence.fps).0.max(1);
    let duration = clip.duration.0;
    let snap = |t: i64| ((t as f64 / frame as f64).round() as i64 * frame).clamp(0, duration);
    // `duration_s` : la durée totale de la cascade, sinon une unité par délai.
    let total = seconds.unwrap_or(CASCADE_DELAY_S * count as f64);
    let total = ((total * FLICKS_PER_SECOND as f64).round() as i64).min(duration);
    let start = snap(shift.0.max(0));
    let end = snap(start + total);
    let linear = json!({"type": "linear"});
    Ok(vec![
        json!({"type": "SetTextStyle", "clips": [clip.id.0], "style": {
            "reveal_unit": if letters { "letter" } else { "word" }, "reveal_effect": "slide"}}),
        key_command(clip, "text_reveal", start as f64, json!(0), &linear),
        key_command(clip, "text_reveal", end as f64, json!(1), &linear),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javascript_rounding_goes_up_on_halves_even_below_zero() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.6), -3.0);
        assert_eq!(js(0.1), 0.1);
        assert_eq!(to_fixed(1.23456, 2), 1.23);
    }

    #[test]
    fn the_seeded_noise_gives_the_numbers_of_mulberry32_in_the_interface() {
        // `seeded(11)` dans `cameraPresets.test.ts` : mêmes trois premiers nombres.
        let mut random = seeded(11);
        let first: Vec<f64> = (0..3).map(|_| random()).collect();
        let reference: Value =
            serde_json::from_str(include_str!("../../../presets/reference.json"))
                .unwrap_or_default();
        assert_eq!(json!(first), reference["seeded_11"]);
    }

    #[test]
    fn every_preset_file_is_read_whole() {
        assert_eq!(animation_presets().len(), 22);
        assert_eq!(camera_presets().len(), 5);
        assert_eq!(group_presets().len(), 9);
        assert!(preset_names().contains(&"camera.shake".to_string()));
        assert!(preset_names().contains(&"group.button".to_string()));
    }
}
