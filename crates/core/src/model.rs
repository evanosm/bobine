//! Modèle de projet v0 (knowledge/02, « Modèle v0 »).
//!
//! Les listes qui changent souvent (séquences, pistes, clips) sont des `imbl::Vector` :
//! des vecteurs « persistants » dont la copie (`clone`) est quasi gratuite, car la copie
//! partage en interne toutes les parties non modifiées. C'est ce qui permet de garder
//! 200 états d'annulation en mémoire pour presque rien.
//!
//! Les doc comments en anglais finissent dans le schéma JSON et les types TS : ils sont lus
//! par le LLM (knowledge/02). Les commentaires `//` en français sont pour les humains.

use crate::crop::Crop;
use crate::fades::Fade;
use crate::graphics::TextSource;
use crate::ids::{ClipId, LinkId, MarkerId, MediaId, ProjectId, RangeId, SequenceId, TrackId};
use crate::speed::{RetimeMode, Speed, SpeedSound};
use crate::time::{Flicks, Rational};
use crate::transitions::Transition;
use imbl::Vector;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Version du format de fichier. À incrémenter à chaque changement incompatible du modèle,
/// avec une migration dans `persist.rs`.
/// 2 (V5) : easing `Spring`, qu'une version 1 de l'app ne saurait pas lire.
/// 3 (V6) : effets des clips, volume et panoramique des pistes.
/// 4 (0.3) : texte animé et pistes de mouvement, qu'une app 0.2 ne saurait pas lire.
/// 5 (0.3) : retrait des domaines supprimés de la v1 à l'ouverture (`persist::strip_removed_domains`).
/// 6 (0.3) : ducking des pistes (`Track.ducking`), qu'une app 0.3.2 perdrait sans le dire.
/// 7 (0.5) : objets nuls et parenté (`ClipSource::Null`, `ClipProps.parent`). SEUL passage de
/// la 0.5 : masques et effets y ajoutent leurs champs en `serde(default)` (docs/milestones/0.5.md).
/// 8 (0.6) : formes, caméra 2D, calques d'effets (`ClipSource::Shape` / `Camera` / `Adjustment`),
/// comportements et lien à la caméra des clips, effets de piste, médias vectoriels. SEUL passage
/// de la 0.6 : les lots A à F ajoutent leurs champs en `serde(default)` (docs/milestones/0.6.md).
/// 9 (refonte des effets, FX-0 à FX-4) : nouveaux types d'effets (zoom d'impact, transformer,
/// flous, lumière, courbes, LUT, composition) qu'une app 0.6.7 ne sait pas lire : elle refuse le
/// projet proprement (`TooNew`) au lieu d'échouer sur un type inconnu. SEUL passage de la refonte.
/// 10 (manques TikTok, 0.8) : mots à venir grisés des sous-titres (`HighlightMode::Dim`), modes de
/// fusion (`ClipProps.blend_mode`), fonds de texte par ligne et par mot : une app 0.7 refuse le
/// projet au lieu d'échouer sur une valeur inconnue. Rien à transformer. Le masque qui suit un nul
/// (`Mask.parent`, suivi d'une zone, 2026-11-30) y entre en `serde(default)`.
/// 11 (dérush par l'IA, 2026-12-03) : plages « à voir » (`MediaRangeKind::Maybe`), groupes de
/// variantes et origine IA des plages (`MediaRange.group`, `by_ai`) : une app 0.8 refuse le projet
/// au lieu d'échouer sur un état inconnu. Rien à transformer.
/// 12 (0.9, compositions HyperFrames) : `MediaAsset.composition`, `ClipProps.composition_values` ;
/// une app 0.8 refuse le projet au lieu de perdre ses compositions. Rien à transformer.
pub const FORMAT_VERSION: u32 = 12;

/// Plus grand côté d'une séquence, en pixels (16K). Au-delà, les calques de texte et les
/// images de rendu ne tiendraient plus en mémoire.
pub const MAX_SEQUENCE_SIDE: u32 = 16_384;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Project {
    pub id: ProjectId,
    pub format_version: u32,
    pub settings: ProjectSettings,
    #[specta(type = Vec<MediaAsset>)]
    pub media: Vector<MediaAsset>,
    #[specta(type = Vec<Sequence>)]
    pub sequences: Vector<Sequence>,
    pub active_sequence: SequenceId,
    /// Font files imported in the project (absolute paths), usable by text clips (V3).
    /// `#[serde(default)]` : un projet d'avant V3 se charge avec une liste vide.
    #[serde(default)]
    pub fonts: Vec<String>,
}

/// Defaults applied to new sequences and new clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    /// Audio sample rate in Hz (48000 by default).
    pub sample_rate: u32,
    /// Default duration of a still image clip.
    pub still_image_duration: Flicks,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        ProjectSettings {
            width: 1920,
            height: 1080,
            fps: Rational::new_unchecked(30, 1),
            sample_rate: 48_000,
            still_image_duration: Flicks::from_seconds(5),
        }
    }
}

/// An imported file. Heavy derived data (proxy, waveform, transcript) lives in the cache,
/// indexed by `fingerprint`, never in the project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MediaAsset {
    pub id: MediaId,
    /// Absolute path of the file when it was imported.
    pub path: String,
    /// Size + hash of the first and last megabytes, to find the cache again.
    pub fingerprint: String,
    /// Probe result. `None` until the background probe finishes (`SetMediaInfo`).
    pub info: Option<MediaInfo>,
    /// Ranges marked on the media while logging rushes (V1): favorites, rejects and the in/out
    /// points of the source monitor. Sorted by start. Project data: undoable.
    /// `#[serde(default)]` : un projet enregistré avant V1 se charge avec une liste vide.
    #[serde(default)]
    pub ranges: Vec<MediaRange>,
    /// Vector image (SVG, 0.6): what the app read in the file. `null` for any other media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<crate::svg::VectorInfo>,
    /// HyperFrames composition (0.9): the settings its page declares. `null` for any other media.
    // `Box` : rare, garde `MediaAsset` petit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<Box<crate::composition::CompositionInfo>>,
}

/// What a media range means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum MediaRangeKind {
    /// A good take, kept for the edit ("F" in the Logging layout).
    Favorite,
    /// A take to ignore ("X").
    Rejected,
    /// The in/out points set in the source monitor ("I" / "O"). At most one per media.
    Marked,
    /// To review: neither kept nor rejected yet (the AI's choice when in doubt).
    Maybe,
}

/// A range of a media, in media time (not timeline time).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MediaRange {
    /// Generated by the caller, unique among all ids of the project.
    pub id: RangeId,
    pub kind: MediaRangeKind,
    /// Start inside the media (0 = first frame of the file).
    pub start: Flicks,
    /// End inside the media, after `start`, at most the media duration.
    pub end: Flicks,
    /// Optional note, e.g. "price question". For a range set by the AI: the reason of its choice.
    #[serde(default)]
    pub label: String,
    /// Variants of the same moment share a group (takes of one sentence, cameras of one instant):
    /// the chosen one is `favorite` or `maybe`, the others `rejected`. `None` = no variants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Set by the AI rushes logging (replaced by its next run); `false` = set by hand, never
    /// touched by the AI.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_ai: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    /// Video file, with or without audio.
    Video,
    /// Audio-only file.
    Audio,
    /// Still image (PNG, JPG): no intrinsic duration.
    Image,
}

/// Probe result of a media file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MediaInfo {
    pub kind: MediaKind,
    /// Total duration. Ignored for still images.
    pub duration: Flicks,
    /// Video size in pixels (0 for audio-only).
    pub width: u32,
    pub height: u32,
    /// Nominal frame rate (ignored for audio-only and images).
    pub fps: Rational,
    /// Number of audio streams. Each one gets its own linked audio clip.
    pub audio_streams: u32,
}

impl MediaInfo {
    pub fn has_video(&self) -> bool {
        matches!(self.kind, MediaKind::Video | MediaKind::Image)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Sequence {
    pub id: SequenceId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    pub sample_rate: u32,
    /// While true and the sequence is empty, the first video clip added sets the
    /// resolution and frame rate (knowledge/02, default sequence settings).
    pub auto_settings: bool,
    /// Display order: first track is shown first.
    #[specta(type = Vec<Track>)]
    pub tracks: Vector<Track>,
    /// Sorted by time.
    pub markers: Vec<Marker>,
    /// Tiny 3 ms fades at every audio clip edge (V4), so that cuts never click. On by default.
    #[serde(default = "default_true")]
    pub micro_fades: bool,
}

/// `serde(default = …)` attend une fonction : un champ absent vaut `true`.
fn default_true() -> bool {
    true
}

impl Sequence {
    /// Fin du dernier clip : la durée de la séquence.
    pub fn duration(&self) -> Flicks {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(Clip::end)
            .max()
            .unwrap_or(Flicks::ZERO)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
}

/// What a track carries (audit 2026-11-24; `Captions`, 0.6.3, is for video tracks). `Voice` tracks drive the ducking of the
/// other tracks (see `TrackDucking`); the other roles are labels for the mixing desk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackRole {
    /// No role chosen.
    #[default]
    Unset,
    Voice,
    Music,
    Ambience,
    /// Video track of subtitles (0.6.3, see `AddCaptions`): follows the ripple cuts of the
    /// media it captions.
    Captions,
}

impl TrackRole {
    pub fn is_unset(&self) -> bool {
        *self == TrackRole::Unset
    }
}

/// Ducking of an audio track (2026-11-25): while a `Voice` track has sound, this track goes
/// down by `amount_db`, then comes back. Computed live by the mixer, at playback and export,
/// so moving, cutting or trimming clips needs nothing else. Writes no keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TrackDucking {
    pub enabled: bool,
    /// Volume change under the voice, in dB, -40 to 0. Default -12.
    pub amount_db: f32,
    /// Time the track takes to go down when the voice starts, 0 to 1 s. Default 0.05 s.
    pub attack: Flicks,
    /// Time the track takes to come back after the voice, 0 to 2 s. Default 0.5 s.
    pub release: Flicks,
}

impl Default for TrackDucking {
    fn default() -> TrackDucking {
        TrackDucking {
            enabled: false,
            amount_db: -12.0,
            attack: Flicks(crate::time::FLICKS_PER_SECOND / 20),
            release: Flicks(crate::time::FLICKS_PER_SECOND / 2),
        }
    }
}

impl TrackDucking {
    pub fn is_default(&self) -> bool {
        *self == TrackDucking::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Track {
    pub id: TrackId,
    pub kind: TrackKind,
    pub name: String,
    pub muted: bool,
    /// Audio tracks: when at least one track is solo, only solo tracks are heard.
    #[serde(default)]
    pub solo: bool,
    pub locked: bool,
    /// Audio tracks (V6): track volume in dB, applied after the clips (mixing desk). 0 = unchanged.
    #[serde(default)]
    pub volume_db: f32,
    /// Audio tracks (V6): stereo pan, -1 = left, 0 = center, 1 = right.
    #[serde(default)]
    pub pan: f32,
    /// Audio tracks (audit 2026-11-24): what the track carries, a label for the mixing desk.
    #[serde(default, skip_serializing_if = "TrackRole::is_unset")]
    pub role: TrackRole,
    /// Audio tracks (2026-11-25): goes down automatically under the voice tracks.
    #[serde(default, skip_serializing_if = "TrackDucking::is_default")]
    pub ducking: TrackDucking,
    /// Sorted by `timeline_start`, never overlapping.
    #[specta(type = Vec<Clip>)]
    pub clips: Vector<Clip>,
    /// Transitions on the cuts of this track (V4). `#[serde(default)]` : un projet d'avant V4
    /// se charge sans transition.
    #[serde(default)]
    pub transitions: Vec<Transition>,
    /// Video tracks (0.6): effects applied to each clip of the track, after the clip's own
    /// effects, before the track opacity. Fixed values. See `AddTrackEffect`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<crate::clip_effects::ClipEffect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Clip {
    pub id: ClipId,
    pub source: ClipSource,
    /// Clips sharing a link (a video and its audio) move, trim and split together.
    pub link: Option<LinkId>,
    /// Position on the timeline, aligned on sequence frames.
    pub timeline_start: Flicks,
    /// Start point inside the source media.
    pub source_in: Flicks,
    /// Length on the timeline (always > 0).
    pub duration: Flicks,
    /// A disabled clip stays on the timeline but is not rendered nor heard.
    pub enabled: bool,
    /// Audio clips: index of the source audio stream played (0 = first). Ignored for video.
    /// `#[serde(default)]` : un projet enregistré avant ce champ se charge avec 0.
    #[serde(default)]
    pub audio_stream: u32,
    pub props: ClipProps,
}

impl Clip {
    pub fn end(&self) -> Flicks {
        self.timeline_start + self.duration
    }

    /// Le média lu par ce clip, `None` pour un texte (V3).
    pub fn media(&self) -> Option<&MediaId> {
        match &self.source {
            ClipSource::Media { id } => Some(id),
            ClipSource::Text(_)
            | ClipSource::Null
            | ClipSource::Shape(_)
            | ClipSource::Camera
            | ClipSource::Adjustment
            | ClipSource::Group(_) => None,
        }
    }

    /// Vrai pour un clip qui ne dessine rien lui-même (0.5-0.6) : nul, caméra, calque d'effets.
    pub fn draws_nothing(&self) -> bool {
        matches!(
            self.source,
            ClipSource::Null | ClipSource::Camera | ClipSource::Adjustment
        )
    }

    /// Vrai pour un objet nul (0.5) : invisible, il ne sert que de parent à d'autres clips.
    pub fn is_null(&self) -> bool {
        matches!(self.source, ClipSource::Null)
    }

    /// Vrai pour un clip dessiné par Bobine (texte) plutôt que lu dans un fichier. Sa taille
    /// est en pixels de séquence (pas « ajustée au cadre » comme un média).
    pub fn is_graphic(&self) -> bool {
        !matches!(self.source, ClipSource::Media { .. })
    }
}

/// What a clip shows or plays: a media file, a text (V3) or a shape (V3). Later
/// (knowledge/08): component instances.
// Format JSON `{"type": "media", "id": "m1"}` inchangé depuis le POC : `Media` est une
// variante à champ nommé dans une énumération « taguée en interne », ce qui produit
// exactement le même JSON que l'ancienne forme. Un ancien projet se charge sans migration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipSource {
    Media {
        id: MediaId,
    },
    /// A text clip (fields of `TextSource` next to `type`).
    // `Box` : le texte pèse plus de 400 octets ; dans le clip, il faisait déborder la pile des
    // morceaux de 64 clips d'`imbl` en debug (0.5). Même JSON, mêmes types TS.
    Text(Box<TextSource>),
    /// A null object (0.5, see `AddNull`): never drawn nor heard. Its position, scale and
    /// rotation (keyframes included) move the clips that have it as `parent`.
    Null,
    /// A shape (0.6, see `AddShape`; fields of `ShapeSource` next to `type`).
    // `Box` : comme le texte, garder `Clip` petit (piège 0.5 de `imbl`).
    Shape(Box<crate::shapes::ShapeSource>),
    /// A 2D camera (0.6, see `AddCamera`): draws nothing, frames the video tracks below its
    /// own. `position` = point looked at, `scale` = zoom, `rotation` = roll.
    Camera,
    /// An effect layer (0.6, see `AddAdjustmentLayer`): draws nothing itself, its effects
    /// apply to the video tracks below it.
    Adjustment,
    /// A group (0.6, see `AddGroup`; fields of `GroupSource` next to `type`): parent of its
    /// children, lays them out with an auto layout, draws only its background.
    // `Box` : garder `Clip` petit (piège 0.5 de `imbl`).
    Group(Box<crate::groups::GroupSource>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ClipProps {
    /// Gain in decibels. 0 = unchanged, -6 = half amplitude.
    pub volume_db: Animatable<f32>,
    /// 0.0 = transparent, 1.0 = opaque.
    pub opacity: Animatable<f32>,
    pub transform: Transform,
    /// Fade at the start of the clip (V4), multiplied with the opacity (video) or the volume
    /// (audio) keyframes. `fade_in + fade_out` never exceeds the clip duration.
    // `#[serde(default)]` sur chaque champ V4 : un projet d'avant V4 se charge sans migration.
    #[serde(default)]
    pub fade_in: Option<Fade>,
    /// Fade at the end of the clip (V4).
    #[serde(default)]
    pub fade_out: Option<Fade>,
    /// Crop and rounded corners (V4), as fractions of the image.
    #[serde(default)]
    pub crop: Crop,
    /// Playback speed (V4): constant, a speed curve or a freeze frame (E1). Media clips only.
    #[serde(default)]
    pub speed: Speed,
    /// Played backwards (E1). `source_in` is then the END of the media used: the frame shown
    /// at the clip start. Media clips only.
    // `#[serde(default)]` sur les champs de E1 : un projet 6 se charge sans migration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
    /// The sound while the speed is not 100 % (E1): follows the speed, or cut.
    #[serde(default, skip_serializing_if = "SpeedSound::is_follow")]
    pub speed_sound: SpeedSound,
    /// How the frames are shown while the speed is not 100 % (0.6.5, see `SetRetime`): repeated
    /// or blended. Media clips only.
    // Omis du JSON en `repeat` : un projet 8 se charge et s'écrit comme avant (pas de migration).
    #[serde(default, skip_serializing_if = "RetimeMode::is_repeat")]
    pub retime: RetimeMode,
    /// Voice cleaning (see `SetCleanVoice`): noise reduction made for speech, from 0 (off) to
    /// 1 (strongest). Audio clips only.
    #[serde(default)]
    pub clean_voice: f32,
    /// Parent clip (0.5, see `SetParent`), usually a null: this clip's position, scale and
    /// rotation are then relative to the parent's, and it follows the parent's motion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ClipId>,
    /// Effect stack (0.5), applied in order: see `AddEffect`. Video tracks only.
    // Omis du JSON quand la pile est vide : un projet sans effet s'écrit comme avant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<crate::clip_effects::ClipEffect>,
    /// Behaviors (0.6): motion without keyframes (spin, float, wiggle, overshoot), added to the
    /// clip's transform before its parents and the camera. See `AddBehavior`. Video tracks only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub behaviors: Vec<crate::behaviors::Behavior>,
    /// How the 2D camera moves this clip (0.6): fixed to the screen or parallax depth. See
    /// `SetCameraLink`.
    #[serde(default, skip_serializing_if = "crate::camera::CameraLink::is_default")]
    pub camera: crate::camera::CameraLink,
    /// Rules of this clip in its auto layout group (0.6): order, size, out of the layout. See
    /// `SetLayoutItem`, `ReorderLayoutItem`.
    // `Box` : la plupart des clips n'en ont pas, `Clip` reste petit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_item: Option<Box<crate::groups::LayoutItem>>,
    /// One top-level layer of an SVG media (0.6, see `SetSvgLayer`): only that layer is drawn,
    /// at its own size, centered on the clip position. `null` = the whole picture. App only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg_layer: Option<u32>,
    /// Settings chosen on a composition clip (0.9, see `SetCompositionValues`); a setting left
    /// out keeps the default of the composition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition_values: Option<Box<crate::composition::CompositionValues>>,
    /// Masks (0.6): closed paths that limit what is visible of the layer (on an effect layer:
    /// where its effects apply), combined in order. See `AddMask`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<crate::masks::Mask>,
    /// How the layer mixes with what is under it (P2). Video clips only. See `SetBlendMode`.
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend_mode: BlendMode,
}

/// Blend mode of a video layer (P2): `normal` covers what is under; `add` and `screen` lighten
/// (light leaks, sparks, glows on black); `multiply` darkens (shadows, textures on white).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
}

impl BlendMode {
    pub fn is_normal(&self) -> bool {
        *self == BlendMode::Normal
    }
}

impl Default for ClipProps {
    fn default() -> Self {
        ClipProps {
            volume_db: Animatable::Static(0.0),
            opacity: Animatable::Static(1.0),
            transform: Transform::default(),
            fade_in: None,
            fade_out: None,
            crop: Crop::default(),
            speed: Speed::default(),
            reversed: false,
            speed_sound: SpeedSound::Follow,
            retime: RetimeMode::Repeat,
            clean_voice: 0.0,
            parent: None,
            effects: Vec::new(),
            behaviors: Vec::new(),
            camera: Default::default(),
            layout_item: None,
            svg_layer: None,
            composition_values: None,
            masks: Vec::new(),
            blend_mode: BlendMode::Normal,
        }
    }
}

/// Isolé dans sa propre struct pour pouvoir y ajouter plus tard des contraintes et des
/// surcharges par format (knowledge/08).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Transform {
    /// Offset of the clip center from the sequence center, in sequence pixels.
    /// `{x: 0, y: 0}` = centered. +x goes right, +y goes down.
    pub position: Animatable<Vec2>,
    /// 1.0 = 100 %.
    pub scale: Animatable<f32>,
    /// Width and height factors (V7), multiplied with `scale`: `{x: 1, y: 1}` = unchanged.
    /// Different values stretch the clip ("unlinked" scale in the Inspector).
    // `#[serde(default = …)]` : un projet d'avant V7 se charge avec (1, 1).
    #[serde(default = "unit_scale")]
    pub scale_xy: Animatable<Vec2>,
    /// Clockwise, in degrees.
    pub rotation: Animatable<f32>,
    /// Pivot for scale and rotation, offset from the clip center, in source pixels.
    // `#[serde(default)]` : un projet 5 écrit sans ancre se charge au centre.
    #[serde(default)]
    pub anchor: Vec2,
}

fn unit_scale() -> Animatable<Vec2> {
    Animatable::Static(Vec2 { x: 1.0, y: 1.0 })
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            position: Animatable::Static(Vec2::ZERO),
            scale: Animatable::Static(1.0),
            scale_xy: unit_scale(),
            rotation: Animatable::Static(0.0),
            anchor: Vec2::ZERO,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
}

/// A property value that is either constant or animated by keyframes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Animatable<T> {
    Static(T),
    /// Sorted by time, at least one keyframe.
    Keyframed(Vec<Keyframe<T>>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Keyframe<T> {
    /// Relative to the clip start.
    pub time: Flicks,
    pub value: T,
    /// Interpolation from this keyframe to the next one.
    pub easing: Easing,
    /// Spatial tangents of a `position` keyframe (0.6, set by the app): absent = straight line.
    /// `schemars(skip)` : hors du schéma de Bob et du MCP (plafond de la requête de base).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub tangents: Option<Tangents>,
}

/// Spatial tangents of a position keyframe (0.6): handles RELATIVE to the keyframe's point, in
/// sequence pixels, like `BezierPoint`. `in_handle` shapes the path arriving at the keyframe,
/// `out_handle` the path leaving it. Both zero = straight line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Tangents {
    pub in_handle: Vec2,
    pub out_handle: Vec2,
}

/// Interpolation curve between two keyframes.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Easing {
    #[default]
    Linear,
    /// Keep the value until the next keyframe (no interpolation).
    Hold,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// CSS-like cubic bezier. `x1` and `x2` in [0, 1]; `y1` and `y2` may go beyond [0, 1] to
    /// overshoot (e.g. back out: 0.34, 1.56, 0.64, 1).
    Bezier {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    /// Spring that settles exactly on the next keyframe (V5). `bounce` in [0, 1]: 0 = no
    /// overshoot, 0.4 = bouncy, 0.8 = elastic. Its duration is the segment's.
    Spring {
        bounce: f32,
    },
}

/// A marker on the timeline ruler. `author` and `resolved` prepare review comments
/// (knowledge/09).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Marker {
    pub id: MarkerId,
    pub time: Flicks,
    /// 0 = point marker, > 0 = range marker.
    pub duration: Flicks,
    pub label: String,
    pub color: MarkerColor,
    pub author: Option<String>,
    pub resolved: bool,
    /// What the marker belongs to (2026-11-26). `time` stays the absolute sequence time for every
    /// anchor: the core recomputes it after each transaction for a clip marker.
    #[serde(default, skip_serializing_if = "MarkerAnchor::is_sequence")]
    pub anchor: MarkerAnchor,
}

/// Where a marker lives: the ruler (whole sequence) or a clip whose content it follows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MarkerAnchor {
    #[default]
    Sequence,
    /// Follows the clip (moves, trims, splits) on the frame of its media at `source_time`,
    /// filled by the core from `time` when the marker is added or moved. Removed with the clip.
    Clip { clip: ClipId, source_time: Flicks },
}

impl MarkerAnchor {
    pub fn is_sequence(&self) -> bool {
        matches!(self, MarkerAnchor::Sequence)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum MarkerColor {
    #[default]
    Blue,
    Green,
    Yellow,
    Orange,
    Red,
    Purple,
}

/// Address of an animatable clip property. Les propriétés sont adressées par ce chemin
/// typé, pas par des champs codés en dur dans l'UI (knowledge/02, « Anticiper l'après-POC »).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum PropPath {
    /// Number, in dB.
    VolumeDb,
    /// Number in [0, 1].
    Opacity,
    /// Vec2, in sequence pixels from the center.
    Position,
    /// Number, 1.0 = 100 %.
    Scale,
    /// Vec2 (V7): width and height factors, multiplied with `scale`. `{x: 1, y: 1}` = unchanged.
    ScaleXy,
    /// Number, in degrees.
    Rotation,
    /// Vec2, not animatable.
    Anchor,
    /// Text clips only: number in [0, 1], fraction of the words (or letters) shown. Keyframes
    /// from 0 to 1 make a typewriter or a word-by-word cascade.
    TextReveal,
    /// `{text_animator: {animator: "a1", param: "offset"}}`. Numbers: `start`, `end`, `offset`,
    /// `amount`, `opacity`, `scale`, `rotation`, `blur`, `tracking`. Vec2: `position`.
    TextAnimator { animator: String, param: String },
    /// Text clips laid along a path (0.3): distance along the path, in pixels.
    TextPathOffset,
    /// A parameter of an effect of the clip (0.5): `{effect: {effect: "fx1", param: "radius"}}`.
    /// Numbers, bounded by the effect (see `AddEffect`).
    Effect {
        effect: crate::ids::EffectId,
        param: String,
    },
    /// Shape clips (0.6): Vec2 `{x: width, y: height}` of a rectangle or an ellipse, pixels.
    ShapeSize,
    /// Rectangle shapes: number, corner radius in pixels.
    CornerRadius,
    /// Polygon and star shapes: number, outer radius in pixels.
    ShapeRadius,
    /// Star shapes: number, inner radius in pixels.
    InnerRadius,
    /// Free path shapes: the Bézier path itself. Set or keyframe it with `SetShapePath` (not
    /// `SetClipProp` / `SetKeyframe`); the other keyframe commands work as usual.
    ShapePath,
    /// Shapes with an outline: number, width in pixels.
    StrokeWidth,
    /// Shapes: number in [0, 1], start of the drawn part of the outline.
    TrimStart,
    /// Shapes: number in [0, 1], end of the drawn part (0 → 1 "draws" the shape).
    TrimEnd,
    /// Shapes: number, shift of the drawn part, in turns.
    TrimOffset,
    /// A parameter of a behavior of the clip (0.6): `{behavior: {behavior: "b1", param:
    /// "speed"}}`. Numbers, bounded by the behavior (see `AddBehavior`).
    Behavior {
        behavior: crate::ids::BehaviorId,
        param: String,
    },
    /// Auto layout groups (0.6): number, space between children, pixels.
    LayoutGap,
    /// Auto layout groups: number, padding of one side, pixels: `{layout_padding: {side: "top"}}`.
    LayoutPadding { side: crate::groups::PaddingSide },
    /// Groups with a background: number, corner radius, pixels.
    GroupCornerRadius,
    /// A setting of a mask of the clip (0.6): `{mask: {mask: "m1", param: "feather"}}`. Numbers:
    /// `feather` (px), `opacity` (0 to 1), `expansion` (px). `path`: set with `SetMaskPath`.
    Mask {
        mask: crate::ids::MaskId,
        param: crate::masks::MaskParam,
    },
}

/// Value for a property: a number or a 2D vector, depending on the `PropPath`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(untagged)]
pub enum PropValue {
    Number(f32),
    Vec2(Vec2),
}

impl Project {
    /// Projet vide : une séquence avec une piste vidéo et une piste audio.
    /// Les ids des pistes sont dérivés de celui de la séquence (déterministe).
    pub fn new(id: ProjectId, sequence: SequenceId) -> Project {
        let settings = ProjectSettings::default();
        let track = |suffix: &str, kind, name: &str| Track {
            id: TrackId::new(sequence.derive(suffix).0),
            kind,
            name: name.to_owned(),
            muted: false,
            solo: false,
            locked: false,
            volume_db: 0.0,
            pan: 0.0,
            role: Default::default(),
            ducking: Default::default(),
            clips: Vector::new(),
            transitions: Vec::new(),
            effects: Vec::new(),
        };
        let first = Sequence {
            id: sequence.clone(),
            name: "Sequence 1".to_owned(),
            width: settings.width,
            height: settings.height,
            fps: settings.fps,
            sample_rate: settings.sample_rate,
            auto_settings: true,
            tracks: Vector::from(vec![
                track("v1", TrackKind::Video, "V1"),
                track("a1", TrackKind::Audio, "A1"),
            ]),
            markers: Vec::new(),
            micro_fades: true,
        };
        Project {
            id,
            format_version: FORMAT_VERSION,
            settings,
            media: Vector::new(),
            sequences: Vector::from(vec![first]),
            active_sequence: sequence,
            fonts: Vec::new(),
        }
    }

    /// La séquence affichée. Le POC n'en montre qu'une (le modèle en supporte plusieurs).
    pub fn active(&self) -> Option<&Sequence> {
        self.sequences.iter().find(|s| s.id == self.active_sequence)
    }

    pub fn asset(&self, id: &MediaId) -> Option<&MediaAsset> {
        self.media.iter().find(|m| &m.id == id)
    }
}
