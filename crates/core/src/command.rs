//! Commandes v0 et transactions (knowledge/02, « Commandes »).
//!
//! Toute modification du projet passe par une `Transaction` envoyée à `dispatch`, que ce soit
//! depuis l'UI, l'agent IA ou, plus tard, un plugin. Les doc comments anglais sont exportés
//! dans `schema/commands.json` : ce sont les descriptions d'outils que lit le LLM.

pub use crate::behaviors::{AddBehavior, RemoveBehavior, SetBehavior};
pub use crate::camera::{AddCamera, SetCameraLink};
use crate::clip_effects::EffectKind;
pub use crate::composition::{SetCompositionValues, SetMediaComposition};
use crate::crop::CropPatch;
use crate::fades::FadeCurve;
use crate::graphics::TextStylePatch;
pub use crate::groups::{
    AddGroup, ReorderLayoutItem, SetAutoLayout, SetGroupBackground, SetLayoutItem, Ungroup,
};
use crate::ids::{
    ClipId, EffectId, LinkId, MarkerId, MediaId, RangeId, SequenceId, TrackId, TransitionId,
};
pub use crate::layer_effects::{
    AddAdjustmentLayer, AddTrackEffect, MoveTrackEffect, RemoveTrackEffect, SetTrackEffect,
};
pub use crate::masks::{AddMask, RemoveMask, SetMask, SetMaskParent, SetMaskPath};
use crate::model::{
    Clip, Easing, Keyframe, Marker, MarkerColor, MediaInfo, MediaRangeKind, PropPath, PropValue,
    Tangents, TrackKind, TrackRole, Vec2,
};
pub use crate::paste_attributes::PasteAttributes;
pub use crate::shapes::{AddShape, SetShape, SetShapePath};
use crate::speed::{RetimeMode, SpeedPreset, SpeedSound};
pub use crate::svg::{SetMediaVector, SetSvgLayer};
use crate::text_animators::{TextAnimator, TextPath};
use crate::time::{Flicks, Rational};
use crate::transitions::{TransitionDirection, TransitionKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// A group of commands applied atomically (all or nothing) as ONE undo step.
/// Times are in flicks (1 second = 705600000). Clip, track, marker and sequence-settings
/// commands target the ACTIVE sequence (`SetActiveSequence` changes it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Transaction {
    /// Short human-readable description shown in the history, e.g. "Remove silences".
    pub label: String,
    pub origin: Origin,
    pub commands: Vec<Command>,
}

/// Who produced a transaction (shown with an icon in the history panel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    User,
    Ai,
    /// A plugin (extension) acting with the `project:write` permission; the label names it.
    Plugin,
}

/// One editing command. `type` selects the command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type")]
pub enum Command {
    ImportMedia(ImportMedia),
    SetMediaInfo(SetMediaInfo),
    AddClip(AddClip),
    DuplicateClip(DuplicateClip),
    PasteClips(PasteClips),
    MoveClip(MoveClip),
    TrimClip(TrimClip),
    RollEdit(RollEdit),
    SlipClip(SlipClip),
    SlideClip(SlideClip),
    SplitClip(SplitClip),
    DeleteClips(DeleteClips),
    RippleDeleteRange(RippleDeleteRange),
    LiftRange(LiftRange),
    SetClipEnabled(SetClipEnabled),
    SetBlendMode(SetBlendMode),
    SetClipProp(SetClipProp),
    SetKeyframe(SetKeyframe),
    RemoveKeyframe(RemoveKeyframe),
    SetKeyframeEasing(SetKeyframeEasing),
    SetKeyframeTangents(SetKeyframeTangents),
    MoveKeyframes(MoveKeyframes),
    ScaleKeyframes(ScaleKeyframes),
    PasteKeyframes(PasteKeyframes),
    ReverseKeyframes(ReverseKeyframes),
    StaggerKeyframes(StaggerKeyframes),
    ClearAnimation(ClearAnimation),
    AddTrack(AddTrack),
    RemoveTrack(RemoveTrack),
    SetTrackState(SetTrackState),
    SetSequenceSettings(SetSequenceSettings),
    CreateSequence(CreateSequence),
    RenameSequence(RenameSequence),
    DuplicateSequence(DuplicateSequence),
    SetActiveSequence(SetActiveSequence),
    DeleteSequence(DeleteSequence),
    SetMediaRange(SetMediaRange),
    RemoveMediaRange(RemoveMediaRange),
    RemoveMedia(RemoveMedia),
    RelinkMedia(RelinkMedia),
    LinkClips(LinkClips),
    UnlinkClips(UnlinkClips),
    AddMarker(AddMarker),
    UpdateMarker(UpdateMarker),
    RemoveMarker(RemoveMarker),
    AddTextClip(AddTextClip),
    SetTextContent(SetTextContent),
    SetTextStyle(SetTextStyle),
    SetTextAnimators(SetTextAnimators),
    SetTextPath(SetTextPath),
    AddCaptions(AddCaptions),
    SplitCaption(SplitCaption),
    MergeCaptions(MergeCaptions),
    ShiftCaptions(ShiftCaptions),
    SetCaptionStyle(SetCaptionStyle),
    ImportFonts(ImportFonts),
    SetClipFade(SetClipFade),
    AddTransition(AddTransition),
    RemoveTransition(RemoveTransition),
    SetTransitionParams(SetTransitionParams),
    SetClipSpeed(SetClipSpeed),
    SetCrop(SetCrop),
    SetCleanVoice(SetCleanVoice),
    ReplaceClipMedia(ReplaceClipMedia),
    AddNull(AddNull),
    SetParent(SetParent),
    ClearParent(ClearParent),
    AddEffect(AddEffect),
    RemoveEffect(RemoveEffect),
    SetEffect(SetEffect),
    MoveEffect(MoveEffect),
    DuplicateEffect(DuplicateEffect),
    ApplyEffectPreset(ApplyEffectPreset),
    PunchIn(PunchIn),
    SetEffectLut(SetEffectLut),
    SetSpeedCurve(SetSpeedCurve),
    SetSpeedSound(SetSpeedSound),
    SetRetime(SetRetime),
    FreezeFrame(FreezeFrame),
    ReverseClip(ReverseClip),
    // 0.6.5 : épingles de la courbe de vitesse, étirer un clip.
    PinSpeedFrame(PinSpeedFrame),
    UnpinSpeedFrame(UnpinSpeedFrame),
    StretchClip(StretchClip),
    // 0.6 (lot 0.6-0) : formes, comportements, caméra, calques d'effets, effets de piste, SVG.
    // Chaque domaine définit ses commandes dans son module (ré-exportées plus bas).
    AddShape(AddShape),
    SetShape(SetShape),
    SetShapePath(SetShapePath),
    AddBehavior(AddBehavior),
    RemoveBehavior(RemoveBehavior),
    SetBehavior(SetBehavior),
    AddCamera(AddCamera),
    SetCameraLink(SetCameraLink),
    AddAdjustmentLayer(AddAdjustmentLayer),
    AddTrackEffect(AddTrackEffect),
    RemoveTrackEffect(RemoveTrackEffect),
    SetTrackEffect(SetTrackEffect),
    MoveTrackEffect(MoveTrackEffect),
    SetMediaVector(SetMediaVector),
    // 0.6-G : groupes et autolayout (`groups.rs`).
    AddGroup(AddGroup),
    SetAutoLayout(SetAutoLayout),
    SetGroupBackground(SetGroupBackground),
    SetLayoutItem(SetLayoutItem),
    ReorderLayoutItem(ReorderLayoutItem),
    Ungroup(Ungroup),
    SetSvgLayer(SetSvgLayer),
    // 0.9 : compositions HyperFrames (`composition.rs`) ; `SetMediaComposition` réservée à l'app.
    SetMediaComposition(SetMediaComposition),
    SetCompositionValues(SetCompositionValues),
    // Masques (0.6, `masks.rs`) : réservés à l'app comme `SetSvgLayer`.
    AddMask(AddMask),
    RemoveMask(RemoveMask),
    SetMask(SetMask),
    SetMaskPath(SetMaskPath),
    // Masque qui suit un clip (2026-11-30) : ouverte à Bob et au MCP (lier un masque existant à un nul).
    SetMaskParent(SetMaskParent),
    // Coller les attributs (0.6.4, `paste_attributes.rs`) : réservée à l'app.
    PasteAttributes(PasteAttributes),
}

/// Register files in the project. Probe, proxy and waveform then run in the background;
/// their result comes back through `SetMediaInfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ImportMedia {
    pub assets: Vec<ImportedAsset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ImportedAsset {
    /// New media id, generated by the caller.
    pub id: MediaId,
    /// Absolute file path.
    pub path: String,
    /// Size + hash of the first and last megabytes (computed by the caller).
    pub fingerprint: String,
}

/// Store the probe result of a media (sent by the app once the background probe ends).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetMediaInfo {
    pub media: MediaId,
    pub info: MediaInfo,
}

/// How a new clip is placed when something is already there (classic three-point editing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    /// Fail if the range is not free (default).
    #[default]
    Free,
    /// Replace what is under the new clip, on its tracks and on the tracks of clips linked to
    /// what gets cut. Nothing moves in time.
    Overwrite,
    /// Push everything at `at` and after to the right, on every unlocked track, to make room.
    /// Clips crossing `at` are split.
    Insert,
}

/// Place a media on a track. If the media has audio, linked audio clips are created with ids
/// `<id>.a1`, `<id>.a2`… on the first audio tracks that are free over that range (with
/// `overwrite`: the first unlocked audio tracks). Clips split by `insert` or `overwrite` get
/// ids starting with `<id>.`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddClip {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    pub media: MediaId,
    /// Video track for a video or image media, audio track for an audio-only media.
    pub track: TrackId,
    /// Timeline position (snapped to the nearest sequence frame).
    pub at: Flicks,
    /// Start point inside the media. Default 0.
    pub source_in: Option<Flicks>,
    /// Default: rest of the media from `source_in` (5 s for a still image).
    pub duration: Option<Flicks>,
    /// Default `free`: fails if the range is not free.
    pub mode: Option<EditMode>,
}

/// Copy a clip (with its linked clips, properties and keyframes) to another place: copy and
/// paste, Alt-drag. Copies of linked clips get ids `<new_id>.2`, `<new_id>.3`…
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DuplicateClip {
    pub clip: ClipId,
    /// Id of the copy, generated by the caller.
    pub new_id: ClipId,
    /// Timeline position of the copy (snapped to the nearest frame).
    pub at: Flicks,
    /// Track of the copy (same kind). Default: the track of the original. Linked copies stay
    /// on the tracks of their originals.
    pub track: Option<TrackId>,
    /// Default `free`.
    pub mode: Option<EditMode>,
}

/// Paste clips from a snapshot taken when they were copied, even if the originals were deleted
/// since (cut and paste). One group of linked clips per command: the first clip is placed at
/// `at`, the others keep their offset. Copies get ids `<new_id>`, `<new_id>.2`, `<new_id>.3`…
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PasteClips {
    pub clips: Vec<PastedClip>,
    /// Id of the first copy, generated by the caller.
    pub new_id: ClipId,
    /// Timeline position of the first copy (snapped to the nearest frame).
    pub at: Flicks,
    /// Default `free`.
    pub mode: Option<EditMode>,
}

/// A copied clip and the track it goes back to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PastedClip {
    pub track: TrackId,
    pub clip: Clip,
}
/// Move a clip in time (and optionally to another track of the same kind).
/// Linked clips move by the same amount in time and stay on their tracks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MoveClip {
    pub clip: ClipId,
    pub track: Option<TrackId>,
    /// New timeline position of the clip start (snapped to the nearest frame).
    pub at: Flicks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Start,
    End,
}

/// Move the start or end edge of a clip (and of its linked clips) by `delta`.
/// Positive delta moves the edge to the right: Start+ shortens the clip, End+ lengthens it.
/// With `ripple`, the clip start stays in place and the following clips on all unlocked
/// tracks shift to close or open the gap. A delta that would go past the start or end of the
/// media stops at that edge (to the frame).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TrimClip {
    pub clip: ClipId,
    pub edge: Edge,
    pub delta: Flicks,
    pub ripple: bool,
}

/// Roll edit: move the cut between `clip` and the clip that starts exactly where it ends, on
/// the same track. `clip` gets longer by `delta`, the next one shorter (or the reverse).
/// The sequence duration does not change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RollEdit {
    /// The clip on the left of the cut.
    pub clip: ClipId,
    pub delta: Flicks,
}

/// Slip: show another part of the media inside the same clip. Position and duration on the
/// timeline do not change, `source_in` moves by `delta` (keyframes stay at the same place
/// in the clip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SlipClip {
    pub clip: ClipId,
    pub delta: Flicks,
}

/// Slide: move a clip by `delta` while the clip ending at its start gets longer (or shorter)
/// and the clip starting at its end gets shorter (or longer). The content of the clip and
/// the sequence duration do not change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SlideClip {
    pub clip: ClipId,
    pub delta: Flicks,
}

/// Cut a clip (and its linked clips) in two at timeline time `at`. The left part keeps
/// its id; the right part gets `new_id` (linked right parts get `<new_id>.2`, `<new_id>.3`…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SplitClip {
    pub clip: ClipId,
    /// Timeline time, strictly inside the clip (snapped to the nearest frame).
    pub at: Flicks,
    /// Id of the new right part, generated by the caller.
    pub new_id: ClipId,
}

/// Delete clips (and their linked clips). With `ripple`, following clips on the same
/// tracks shift left to close the gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DeleteClips {
    pub clips: Vec<ClipId>,
    pub ripple: bool,
}

/// Remove the time range [start, end) from the given tracks and shift everything after it
/// to the left by (end - start). Clips crossing the range are trimmed or split; split right
/// parts get ids `<id_prefix>.<n>`. Every track holding a clip linked to an affected clip
/// must be listed. This is the building block of silence removal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RippleDeleteRange {
    pub tracks: Vec<TrackId>,
    pub start: Flicks,
    pub end: Flicks,
    /// Prefix for the ids of clips created by splits, generated by the caller.
    pub id_prefix: String,
}

/// Lift: remove the time range [start, end) from the given tracks and leave a gap (nothing
/// moves). Clips crossing the range are trimmed or split; split right parts get ids
/// `<id_prefix>.<n>`. Every track holding a clip linked to an affected clip must be listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct LiftRange {
    pub tracks: Vec<TrackId>,
    pub start: Flicks,
    pub end: Flicks,
    /// Prefix for the ids of clips created by splits, generated by the caller.
    pub id_prefix: String,
}

/// Blend mode of video clips (P2): `normal`, `add` and `screen` (lighten: light leaks, sparks,
/// glows shot on black), `multiply` (darken: shadows, textures shot on white). Effect layers,
/// audio clips and cameras have none.
/// Example: `{clips: ["leak"], mode: "screen"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetBlendMode {
    pub clips: Vec<ClipId>,
    pub mode: crate::model::BlendMode,
}

/// Enable or disable clips (and their linked clips). Disabled clips are neither shown nor heard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetClipEnabled {
    pub clips: Vec<ClipId>,
    pub enabled: bool,
}

/// Set a property to a constant value (removes its keyframes).
/// Examples: `{prop: "volume_db", value: -18}`, `{prop: "position", value: {x: 100, y: -50}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetClipProp {
    pub clip: ClipId,
    pub prop: PropPath,
    pub value: PropValue,
}

/// Add or replace a keyframe. The property becomes animated if it was constant.
/// Example, slow zoom over a 4 s clip: keyframes scale=1.0 at 0 and scale=1.1 at 2822400000.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetKeyframe {
    pub clip: ClipId,
    pub prop: PropPath,
    /// Relative to the clip start, between 0 and the clip duration.
    pub time: Flicks,
    pub value: PropValue,
    /// Interpolation towards the next keyframe. When omitted: the easing of the keyframe
    /// replaced at the same time, else `ease_in_out` (`linear` for `volume_db`).
    pub easing: Option<Easing>,
}

/// A keyframe, addressed by its clip, property and exact time (relative to the clip start).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct KeyframeRef {
    pub clip: ClipId,
    pub prop: PropPath,
    pub time: Flicks,
}

/// Set the easing of several keyframes (the curve from each one to the NEXT keyframe).
/// Example, "make the title come in with a bounce": the first position keyframe of the title
/// gets `{type: "spring", bounce: 0.5}`. "Soften every animation of the clip": every keyframe
/// of the clip gets `{type: "ease_in_out"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetKeyframeEasing {
    pub keys: Vec<KeyframeRef>,
    pub easing: Easing,
}

/// Spatial tangents of a `position` keyframe (0.6): curve the motion path. Handles relative to
/// the keyframe's point, in sequence pixels. `null` or both zero = straight line again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetKeyframeTangents {
    pub clip: ClipId,
    pub time: Flicks,
    pub tangents: Option<Tangents>,
}

/// Move keyframes in time by `delta` (positive = later). They must stay within their clip.
/// A moved keyframe replaces a keyframe that was not moved at the same time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MoveKeyframes {
    pub keys: Vec<KeyframeRef>,
    pub delta: Flicks,
}

/// Stretch or squeeze keyframes in time around `pivot`, by the factor `num / den`
/// (2/1 = twice as slow, 1/2 = twice as fast). `pivot` is a time in the SEQUENCE (not relative
/// to a clip), so keyframes of several clips scale together. They must stay within their clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ScaleKeyframes {
    pub keys: Vec<KeyframeRef>,
    pub pivot: Flicks,
    pub num: u32,
    pub den: u32,
}

/// One copied keyframe, its time relative to the first copied keyframe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CopiedKeyframe {
    pub prop: PropPath,
    pub offset: Flicks,
    pub value: PropValue,
    pub easing: Easing,
}

/// Paste copied keyframes on a clip, the first one at `at` (relative to the clip start),
/// relative times kept. Each one replaces a keyframe at the same time on the same property.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PasteKeyframes {
    pub clip: ClipId,
    pub at: Flicks,
    pub keys: Vec<CopiedKeyframe>,
}

/// Reverse keyframes in time: on each property, the selected keyframes are mirrored between
/// the first and the last of them, and their easings play backwards (ease in becomes ease out).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ReverseKeyframes {
    pub keys: Vec<KeyframeRef>,
}

/// Stagger: every keyframe of the n-th clip of `clips` (from 0) moves by n × `step`, so the
/// clips animate one after the other. Keyframes must stay within their clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct StaggerKeyframes {
    pub clips: Vec<ClipId>,
    pub step: Flicks,
}

/// Remove the whole animation of a property (or of every property of the clip when `prop` is
/// omitted). The property keeps its value at `at` (relative to the clip start, default 0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ClearAnimation {
    pub clip: ClipId,
    pub prop: Option<PropPath>,
    pub at: Option<Flicks>,
}

/// Remove the keyframe at `time`. When the last one is removed, the property becomes
/// constant with that keyframe's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveKeyframe {
    pub clip: ClipId,
    pub prop: PropPath,
    pub time: Flicks,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddTrack {
    /// New track id, generated by the caller.
    pub id: TrackId,
    pub kind: TrackKind,
    /// Display position. Default: after the last track of the same kind.
    pub index: Option<u32>,
    /// Default: "V<n>" or "A<n>".
    pub name: Option<String>,
}

/// Remove a track and all its clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveTrack {
    pub track: TrackId,
}

/// Change a track's state. Omitted fields are left unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTrackState {
    pub track: TrackId,
    pub muted: Option<bool>,
    /// Audio tracks only: solo this track (others are muted while a solo exists).
    pub solo: Option<bool>,
    pub locked: Option<bool>,
    pub name: Option<String>,
    /// Audio tracks (V6, mixing desk): track volume in dB, -60 to 12.
    #[serde(default)]
    pub volume_db: Option<f32>,
    /// Audio tracks (V6): stereo pan, -1 (left) to 1 (right).
    #[serde(default)]
    pub pan: Option<f32>,
    /// Audio tracks (audit 2026-11-24): what the track carries (voice, music, ambience).
    /// `voice` tracks drive the ducking of the other tracks.
    #[serde(default)]
    pub role: Option<TrackRole>,
    /// Audio tracks (2026-11-25): lower this track automatically while a `voice` track has
    /// sound ("lower the music under the voice"). Live, follows every edit, no keyframe.
    #[serde(default)]
    pub ducking: Option<DuckingChange>,
}

/// Ducking settings of a track. Omitted fields are left unchanged. Example, music 15 dB under
/// the voice: `{enabled: true, amount_db: -15}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DuckingChange {
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Volume change under the voice, in dB, -40 to 0 (default -12).
    #[serde(default)]
    pub amount_db: Option<f32>,
    /// Time to go down when the voice starts, 0 to 1 s (default 0.05 s).
    #[serde(default)]
    pub attack: Option<Flicks>,
    /// Time to come back after the voice, 0 to 2 s (default 0.5 s).
    #[serde(default)]
    pub release: Option<Flicks>,
}

/// Change the active sequence settings at any time, in ONE undo step. Omitted fields are left
/// unchanged. Setting any value turns off the automatic settings from the first clip.
///
/// Existing clips are conformed:
/// - new size or ratio: every video clip is rescaled and its position moved according to
///   `conform` (default `fit`);
/// - new frame rate: every cut keeps its position in time, then snaps to the nearest frame of
///   the new rate (clip starts and ends, markers). Content is kept: `source_in` follows the
///   start.
///
/// Example, switch to a square 1080x1080 format keeping the picture whole:
/// `{width: 1080, height: 1080, conform: "fit"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetSequenceSettings {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<Rational>,
    /// Re-enable (true) or disable (false) settings taken from the first clip.
    pub auto_settings: Option<bool>,
    /// How existing clips adapt to a new size. Default `fit`.
    /// `#[serde(default)]` : une commande écrite avant V1 (journal, agent) reste valide.
    #[serde(default)]
    pub conform: Option<ConformStrategy>,
    /// Tiny 3 ms fades at every audio clip edge so that cuts never click (on by default).
    #[serde(default)]
    pub micro_fades: Option<bool>,
}

/// How existing clips adapt when the sequence size or ratio changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum ConformStrategy {
    /// The whole old frame stays visible in the new one (bars if the ratio differs).
    #[default]
    Fit,
    /// The old frame covers the new one (edges cropped if the ratio differs).
    Fill,
    /// Clips keep their size in pixels, positions anchored to the center.
    KeepPixelSize,
}

/// Create a new empty sequence (one video track `<id>.v1`, one audio track `<id>.a1`) and make
/// it the active one. Omitted settings come from the project defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CreateSequence {
    /// New sequence id, generated by the caller.
    pub id: SequenceId,
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<Rational>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RenameSequence {
    pub sequence: SequenceId,
    pub name: String,
}

/// Copy a sequence (tracks, clips, markers, settings) and make the copy active, e.g. to try
/// another format on the same edit. Ids inside the copy are derived: `<new_id>.<old id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DuplicateSequence {
    pub sequence: SequenceId,
    /// Id of the copy, generated by the caller.
    pub new_id: SequenceId,
    /// Default: "<name> (copy)".
    pub name: Option<String>,
}

/// Show another sequence (the composition tabs above the timeline).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetActiveSequence {
    pub sequence: SequenceId,
}

/// Delete a sequence (composition) with its tracks, clips and markers. Media stay in the
/// project. The last sequence cannot be deleted (`last_sequence`). If it was the active one,
/// the next sequence (or the previous one if it was the last tab) becomes active.
/// Example: `{sequence: "s2"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DeleteSequence {
    pub sequence: SequenceId,
}

/// Add or replace (same `id`) a range marked on a media: favorite, rejected, or the in/out
/// points (`marked`, at most one per media: a new one replaces the previous one).
/// Times are media times. Example, mark 12.5 s to 20 s of a rush as a favorite:
/// `{media: "m1", id: "<new id>", kind: "favorite", start: 8820000000, end: 14112000000,
/// label: "price"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetMediaRange {
    pub media: MediaId,
    /// Range id, generated by the caller (reuse an existing id to change that range).
    pub id: RangeId,
    pub kind: MediaRangeKind,
    pub start: Flicks,
    pub end: Flicks,
    /// Optional short note.
    #[serde(default)]
    pub label: Option<String>,
    /// Variants of one moment share a group (see `MediaRange.group`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Set by the AI rushes logging.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_ai: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveMediaRange {
    pub media: MediaId,
    pub id: RangeId,
}

/// Remove a media from the project (the file on disk is never touched). Refused while a clip,
/// in any sequence, still reads it: remove those clips first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveMedia {
    pub media: MediaId,
}

/// Point a media at another file (offline media found again). Clips keep reading the same
/// media id; the new file is probed again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RelinkMedia {
    pub media: MediaId,
    /// Absolute path of the new file.
    pub path: String,
    /// Size + hash of the first and last megabytes of the new file (computed by the caller).
    pub fingerprint: String,
}

/// Link clips so they move, trim and split together. They must share position and duration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct LinkClips {
    pub clips: Vec<ClipId>,
    /// New link id, generated by the caller.
    pub link: LinkId,
}

/// Unlink clips so they can be edited separately.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct UnlinkClips {
    pub clips: Vec<ClipId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddMarker {
    /// The id is generated by the caller.
    pub marker: Marker,
}

/// Change a marker. Omitted fields are left unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct UpdateMarker {
    pub id: MarkerId,
    pub time: Option<Flicks>,
    pub duration: Option<Flicks>,
    pub label: Option<String>,
    pub color: Option<MarkerColor>,
    pub resolved: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveMarker {
    pub id: MarkerId,
}

/// Add a text clip (title, lower third) on a video track.
/// The text is centered on `position` (default: center of the frame). Animate its entrance
/// with keyframes: on `opacity`, `scale`, `position`, or on `text_reveal` (0 → 1) for a
/// typewriter / word cascade (`style.reveal_unit`, `style.reveal_effect`).
/// Example, a title at the top for 3 s:
/// `{id: "<new id>", track: "v2", at: 0, duration: 2116800000, text: "Day 1",
///  style: {font_family: "Anton", font_size: 140, uppercase: true}, position: {x: 0, y: -600}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddTextClip {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    /// A video track.
    pub track: TrackId,
    /// Timeline position (snapped to the nearest frame).
    pub at: Flicks,
    /// Default: the project still image duration (5 s).
    pub duration: Option<Flicks>,
    pub text: String,
    /// Style changes from the default (white Montserrat 800, 96 px, centered).
    pub style: Option<TextStylePatch>,
    /// Offset of the text center from the frame center, in sequence pixels.
    pub position: Option<Vec2>,
    /// Default `free`: fails if the range is not free.
    pub mode: Option<EditMode>,
}

/// Replace the text of a text clip (style and animation are kept).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTextContent {
    pub clip: ClipId,
    pub text: String,
}

/// Change the style of text clips. Omitted fields are left unchanged.
/// Example, yellow text with a thick black outline:
/// `{clips: ["c1"], style: {fill: {type: "solid", color: "#FFE600"},
///   stroke: {enabled: true, color: "#000000", width: 8}}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTextStyle {
    pub clips: Vec<ClipId>,
    pub style: TextStylePatch,
}

/// Replace the text animators of a text clip (0.3): add, remove, reorder or change them by
/// sending the whole new list (`[]` removes them all). Animators by letter, word or line
/// select units with a range and change their offset, opacity, scale, rotation, blur, color
/// and tracking. Animate their numbers with `SetKeyframe`,
/// `prop: {text_animator: {animator: "<id>", param: "offset"}}`.
/// Example, words rising and fading in one after the other during the first 0.8 s:
/// `{clip: "c1", animators: [{id: "a1", unit: "word", shape: "ramp_down", start: {type: "static", value: 0},
///   end: {type: "static", value: 40}, offset: {type: "keyframed", value: [{time: 0, value: -40, easing: {type: "linear"}},
///   {time: 564480000, value: 100, easing: {type: "linear"}}]}, opacity: {type: "static", value: 0},
///   position: {type: "static", value: {x: 0, y: 60}}}]}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTextAnimators {
    pub clip: ClipId,
    pub animators: Vec<TextAnimator>,
}

/// Lay the text of a text clip along a path (0.3), or `path: null` to put it back on straight
/// lines. Points are in sequence pixels from the clip center. Move the text along the path with
/// `SetKeyframe`, `prop: "text_path_offset"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTextPath {
    pub clip: ClipId,
    pub path: Option<TextPath>,
}

/// Make font files (TTF, OTF) available to the text clips of this project. Their family names
/// then work in `font_family`. Already imported files are ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ImportFonts {
    /// Absolute file paths.
    pub paths: Vec<String>,
}

/// Fade clips in and/or out, on top of their keyframes: video clips fade their opacity, audio
/// clips their volume. Only the listed clips change (list the linked audio too to fade both).
/// Omitted edges are left unchanged; `duration: 0` removes that fade. `fade_in + fade_out`
/// must fit in the clip.
/// Example, "fade out the music over 1 s": `{clips: ["<music clip>"],
/// fade_out: {duration: 705600000}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetClipFade {
    pub clips: Vec<ClipId>,
    pub fade_in: Option<FadeChange>,
    pub fade_out: Option<FadeChange>,
}

/// A fade to set on one edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct FadeChange {
    /// Length of the fade (0 removes it). Snapped to sequence frames.
    pub duration: Flicks,
    /// Default: the current curve of that fade, else `constant_power` for audio clips and
    /// `s_curve` for video clips.
    pub curve: Option<FadeCurve>,
}

/// Put a transition on the cut at the END of `clip` (between `clip` and the clip that starts
/// exactly where it ends, on the same track). It is centered on the cut and uses media
/// beyond both clip edges: without enough media the command fails with
/// `not_enough_material`, which gives the longest possible duration. A transition already on
/// that cut is replaced. On a video track, linked audio clips meeting at the same cut get a
/// constant-power audio crossfade too (ids `<id>.a1`, `<id>.a2`...).
/// Example, a 1 s cross dissolve after clip c1:
/// `{id: "<new id>", clip: "c1", kind: "crossfade", duration: 705600000}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddTransition {
    /// New transition id, generated by the caller.
    pub id: TransitionId,
    /// The clip on the LEFT of the cut.
    pub clip: ClipId,
    pub kind: TransitionKind,
    /// Default 0.5 s (snapped to frames).
    pub duration: Option<Flicks>,
    /// Push, slide, wipe. Default `left`.
    pub direction: Option<TransitionDirection>,
    /// Default `ease_in_out`.
    pub easing: Option<Easing>,
    /// Default true: also crossfade the linked audio at the same cut.
    pub with_audio: Option<bool>,
}

/// Remove transitions (and the audio crossfades added with them, ids `<id>.a<n>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveTransition {
    pub transitions: Vec<TransitionId>,
}

/// Change a transition. Omitted fields are left unchanged. Its audio crossfades follow the
/// new duration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetTransitionParams {
    pub transition: TransitionId,
    pub kind: Option<TransitionKind>,
    pub duration: Option<Flicks>,
    pub direction: Option<TransitionDirection>,
    pub easing: Option<Easing>,
}

/// Change the constant speed of media clips (and of their linked clips): 2.0 = twice as
/// fast, 0.5 = half speed, from 0.1 to 10; the sound keeps its pitch. The clip keeps the
/// same media, so its duration becomes `media / rate`. With `ripple`, what follows on every
/// unlocked track moves to close or open the gap; without, a longer clip stops at the next
/// clip (its end is cut) and a shorter one leaves a gap.
/// Example, slow motion at 50 %: `{clips: ["c1"], rate: 0.5, ripple: true}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetClipSpeed {
    pub clips: Vec<ClipId>,
    pub rate: f32,
    pub ripple: bool,
}

/// Crop clips: fractions of the image removed on each side (0 to 1) and rounded corners
/// (`radius`, 0 = square, 1 = fully round). Omitted fields are left unchanged.
/// Example, crop 10 % on the left and right with soft corners:
/// `{clips: ["c1"], crop: {left: 0.1, right: 0.1, radius: 0.2}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetCrop {
    pub clips: Vec<ClipId>,
    pub crop: CropPatch,
}

/// Clean the voice of audio clips: removes background noise (hiss, hum, fan) from speech with
/// a noise reduction made for voices. `amount` from 0 (off, the default) to 1 (strongest);
/// 0.8 is a good start. Applies to the whole clip. Example: `{clips: ["voice"], amount: 0.8}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetCleanVoice {
    pub clips: Vec<ClipId>,
    pub amount: f32,
}

/// Make a video clip show another media (an upscaled or interpolated render of its media, for
/// example) without moving it: position, duration, speed, properties, keyframes, fades, link
/// and transitions stay. Only this clip changes: its linked audio keeps playing the original.
/// `source_in` is where the clip starts in the NEW media. Refused if the clip is not a media
/// clip on a video track, if the new media has no image, or if it is too short for
/// `source_in` plus the media the clip plays.
/// Example: `{clip: "c1", media: "m2", source_in: 0}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ReplaceClipMedia {
    pub clip: ClipId,
    pub media: MediaId,
    pub source_in: Flicks,
}

/// Add a null object (0.5): an invisible clip on a video track, never rendered. Animate its
/// position, scale and rotation like any clip (`SetKeyframe`, `PasteKeyframes`), then make
/// other clips follow it with `SetParent`. Example: `{id: "<new id>", track: "v2", at: 0,
/// duration: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddNull {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    /// A video track with room at `at`.
    pub track: TrackId,
    /// Timeline position (snapped to the nearest frame).
    pub at: Flicks,
    /// Default: the project still image duration (5 s).
    pub duration: Option<Flicks>,
}

/// Make clips follow a parent (0.5), usually a null: their position, scale and rotation become
/// relative to the parent's position, scale and rotation (its stretch and anchor are not
/// passed on). Each clip keeps its picture at `at` (sequence time, default: the clip start):
/// its keyframes are converted, then it follows the parent's motion. Clips and parent are on
/// video tracks of the active sequence, any track; loops are refused (at most 16 levels).
/// Example: `{clips: ["title"], parent: "null1", at: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetParent {
    pub clips: Vec<ClipId>,
    pub parent: ClipId,
    pub at: Option<Flicks>,
}

/// Detach clips from their parent (0.5). Each clip keeps its picture at every instant: its
/// keyframes are converted (one per frame when the parent was animated). Deleting a parent
/// does the same to its children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ClearParent {
    pub clips: Vec<ClipId>,
}

/// Add an effect to the stack of video clips (images, videos, texts), with a preset. Without
/// `preset`, the effect comes with the one a drag would give (it looks right at once).
/// `index`: place in the stack (0 = applied first), default at the end. The same `effect` id
/// is used on every clip (ids are unique within a clip). At most 16 effects per clip.
/// Kinds and presets: shake (`handheld`, `impact`, `earthquake`), flash (`white`, `soft`,
/// `black`), gaussian_blur (`light`, `medium`, `strong`), vignette (`subtle`, `cinema`,
/// `tunnel`), color (`auto_soft`, `punchy`, `bright`, `neutral`), filter (one preset per look:
/// `warm`, `cool`, `mono`, `faded`, `cinema`, `vintage`, `vivid`, `night`), corner_pin (`none`;
/// params `tl_x`, `tl_y`, `tr_x`, `tr_y`, `br_x`, `br_y`, `bl_x`, `bl_y` = offset of each corner in
/// source pixels, perspective warp; non-convex corners draw nothing), punch_in (`light`,
/// `strong`, `beat`), transform (`none`), directional_blur (`horizontal`, `vertical`),
/// radial_blur (`zoom`, `swirl`), sharpen (`light`, `crisp`), glow (`soft`, `neon`),
/// chromatic_aberration (`light`, `strong`), grain (`film`, `vhs`), glitch (`micro`, `strong`),
/// curves (`neutral`, `contrast`, `faded`), lut (`none`; its `.cube` file is chosen by the user),
/// chroma_key (`green`, `blue`), drop_shadow (`soft_shadow`, `outline`), mosaic (`medium`, `strong`).
/// Motion effects (shake, punch_in, transform) move the
/// picture on top of the clip frame: they never change the clip transform or its keyframes.
/// Example: `{clips: ["c1"], effect: "fx1", kind: "shake", preset: "impact", index: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddEffect {
    pub clips: Vec<ClipId>,
    pub effect: EffectId,
    pub kind: EffectKind,
    pub preset: Option<String>,
    pub index: Option<u32>,
}

/// Remove an effect from clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct RemoveEffect {
    pub clips: Vec<ClipId>,
    pub effect: EffectId,
}

/// Change an effect: parameters (a static value replaces any keyframes of that parameter;
/// animate with `SetKeyframe` and `prop: {effect: {effect, param}}`), options (`color`
/// "#RRGGBB" of a flash or glow, `look` of a filter, choices like `mode`), on/off, random seed
/// (shake, grain, glitch). Omitted fields
/// are left unchanged. Example: `{clips: ["c1"], effect: "fx1", params: {radius: 20},
/// options: {}, enabled: null, seed: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetEffect {
    pub clips: Vec<ClipId>,
    pub effect: EffectId,
    #[serde(default)]
    pub params: BTreeMap<String, f32>,
    #[serde(default)]
    pub options: BTreeMap<String, String>,
    pub enabled: Option<bool>,
    pub seed: Option<u32>,
}

/// Move an effect in the stack of a clip (`index` 0 = applied first).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MoveEffect {
    pub clip: ClipId,
    pub effect: EffectId,
    pub index: u32,
}

/// Copy an effect (settings and keyframes) right after itself in the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct DuplicateEffect {
    pub clip: ClipId,
    pub effect: EffectId,
    pub new_effect: EffectId,
}

/// Reset an effect to one of its presets (see `AddEffect`); its keyframes are replaced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ApplyEffectPreset {
    pub clips: Vec<ClipId>,
    pub effect: EffectId,
    pub preset: String,
}

/// Punch-in (impact zoom): adds a `punch_in` effect to the clip stack, drawn on top of the
/// clip frame (the clip scale and its keyframes are never touched). From `at` (relative to the
/// clip start) the clip zooms in by `amount` % (default 4) in `frames` frames (default 6), then
/// comes back in `release` frames (default 12; 0 = stays zoomed). `effect`: id of the new
/// effect (default `punch`, `punch2`…). On a null or a camera it writes scale keyframes
/// instead. Example: `{clip: "c1", at: 705600000, amount: null, frames: null, release: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PunchIn {
    pub clip: ClipId,
    pub at: Flicks,
    pub amount: Option<f32>,
    pub frames: Option<u32>,
    pub release: Option<u32>,
    #[serde(default)]
    pub effect: Option<EffectId>,
}

/// Choose the `.cube` file of a `lut` effect, on a clip (`clip`) or a track (`track`), one of
/// the two. `path`: absolute path of a local `.cube` file, empty = no file. Reserved to the app
/// (the user picks the file): an agent never sends a path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetEffectLut {
    pub clip: Option<ClipId>,
    pub track: Option<TrackId>,
    pub effect: EffectId,
    pub path: String,
}

/// Speed curve (speed ramp) on media clips and their linked clips: a `preset`, or your own
/// `keyframes` (times relative to the clip start, in flicks; speed from 0.1 to 10; same easings
/// as other keyframes; 2 to 64 keyframes). The clip keeps the same media, so its duration
/// becomes the time it takes to read it along the curve (to the nearest frame). `sound`:
/// `follow` keeps the sound at the speed, `mute` cuts it wherever the speed is not 100 %;
/// omitted = the preset's (`mute` for ramp_up, ramp_down, impact; `follow` for slow_middle),
/// or unchanged with `keyframes`. `ripple` as in `SetClipSpeed`. Back to a constant speed:
/// `SetClipSpeed`. With `keep_duration`, the clip keeps its length and reads the media the
/// curve asks for instead (refused if that goes past the end of the media); `ripple` is then
/// ignored. Pins of the previous curve stay where a keyframe still sits at their time.
/// Example, a fast-slow-fast hit: `{clips: ["c1"], preset: "impact", ripple: true}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetSpeedCurve {
    pub clips: Vec<ClipId>,
    pub preset: Option<SpeedPreset>,
    pub keyframes: Option<Vec<Keyframe<f32>>>,
    pub sound: Option<SpeedSound>,
    pub ripple: bool,
    #[serde(default)]
    pub keep_duration: bool,
}

/// Pin a frame on a beat (speed ramp, 0.6.5): the frame shown at `frame_at` (sequence time,
/// inside the media `clip`) is shown at `to` instead (sequence time, inside the clip). The
/// speed curve is rebuilt around it: nothing moves before the previous pin nor after the next
/// one (or the clip end), and the clip keeps its length. When `frame_at` is an existing pin,
/// that pin moves. Refused when it would need a speed outside 10 % to 1000 %. Example, the
/// impact shown at 3 s lands on the beat at 2.5 s: `{clip: "c1", frame_at: 2116800000,
/// to: 1764000000}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PinSpeedFrame {
    pub clip: ClipId,
    pub frame_at: Flicks,
    pub to: Flicks,
}

/// Remove a pin of a speed curve (0.6.5) at `at` (sequence time): its keyframe stays, it can
/// move again when other frames are pinned. Example: `{clip: "c1", at: 1764000000}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct UnpinSpeedFrame {
    pub clip: ClipId,
    pub at: Flicks,
}

/// Stretch a media clip (and its linked clips) to `duration` (0.6.5, rate stretch): it keeps
/// the same media and its speed curve keeps its shape, so its speed changes (refused outside
/// 10 % to 1000 %). The start stays in place. With `ripple`, what follows on every unlocked
/// track moves; without, a longer clip stops at the next clip. Example, a clip made 2 s long:
/// `{clip: "c1", duration: 1411200000, ripple: true}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct StretchClip {
    pub clip: ClipId,
    pub duration: Flicks,
    pub ripple: bool,
}

/// What the sound of media clips (and their linked clips) does while their speed is not
/// 100 %: `follow` (keeps its pitch) or `mute`. Example: `{clips: ["c1"], sound: "mute"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetSpeedSound {
    pub clips: Vec<ClipId>,
    pub sound: SpeedSound,
}

/// How the frames of media clips are shown while their speed is not 100 % (0.6.5): `repeat`
/// (each frame held) or `blend` (frame blending, smoother slow motion). Example:
/// `{clips: ["c1"], mode: "blend"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetRetime {
    pub clips: Vec<ClipId>,
    pub mode: RetimeMode,
}

/// Freeze frame: insert a still of the frame shown at `at` (sequence time, inside the video
/// `clip`) lasting `duration` (default 3 s). The clip is split at `at` and everything after
/// `at` on every unlocked track moves right by `duration` (the sound pauses too). The still is
/// a clip with `speed: {type: "freeze"}`, without sound. Split parts get ids `<new_id>.e.<n>`.
/// Example: `{clip: "c1", at: 1411200000, new_id: "still1", duration: 705600000}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct FreezeFrame {
    pub clip: ClipId,
    pub at: Flicks,
    /// Id of the still, generated by the caller.
    pub new_id: ClipId,
    pub duration: Option<Flicks>,
}

/// Play media clips (and their linked clips) backwards, or forwards again. Position,
/// duration, speed and media used do not change; the sound plays backwards too.
/// Example: `{clips: ["c1"], reversed: true}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ReverseClip {
    pub clips: Vec<ClipId>,
    pub reversed: bool,
}

/// Effet à exécuter HORS de `core` après une transaction (tâche de fond).
/// `apply` ne lit jamais de fichier : il demande à l'app de le faire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SideEffect {
    /// Lancer le probe d'un média, puis renvoyer le résultat avec `SetMediaInfo`.
    ProbeMedia { media: MediaId, path: String },
}

// ---------------------------------------------------------------------------------------
// Sous-titres (0.6.3), voir `captions.rs`
// ---------------------------------------------------------------------------------------

/// One subtitle of `AddCaptions`: its text, where it sits and where its words come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CaptionItem {
    /// At most two lines (`\n`). One entry of `caption.words` per word of the text.
    pub text: String,
    /// Timeline position (snapped to the nearest frame).
    pub at: Flicks,
    pub duration: Flicks,
    /// The spoken media and the time of each word, in the clip (0 = `at`).
    pub caption: crate::captions::CaptionSource,
}

/// Add subtitles on a subtitle track, created on top of the others (video, role `captions`) when `track` does not
/// exist. Each subtitle is a text clip `<id_prefix>.<n>` that keeps its words (cuts, splits and
/// ripple cuts of the captioned media follow them). Bobine builds the items from the transcript
/// (action "Generate subtitles", tool `add_captions`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddCaptions {
    pub track: TrackId,
    /// Name of the new track.
    pub name: Option<String>,
    pub id_prefix: String,
    pub items: Vec<CaptionItem>,
    /// Style changes from the default, like `AddTextClip`.
    pub style: Option<TextStylePatch>,
    pub position: Option<Vec2>,
}

/// Split a subtitle before word number `before_word` (1 = after the first). The cut is at the
/// middle of the pause between the two words; the right part gets `new_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SplitCaption {
    pub clip: ClipId,
    pub before_word: u32,
    pub new_id: ClipId,
}

/// Merge two consecutive subtitles: `first` absorbs `second`. It keeps its id and takes the words and
/// the time of `second`, which disappears.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct MergeCaptions {
    pub first: ClipId,
    pub second: ClipId,
}

/// Move every subtitle of a subtitle track by `delta`. Negative = earlier, snapped to the
/// frame. Fails if the first one would start before 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ShiftCaptions {
    pub track: TrackId,
    pub delta: Flicks,
}

/// Give every subtitle of a subtitle track the same look: `style` changes the text style (omitted
/// fields unchanged), `highlight` the active-word effect (`null` removes it), `position` the place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetCaptionStyle {
    pub track: TrackId,
    pub style: TextStylePatch,
    pub highlight: Option<crate::captions::CaptionHighlight>,
    /// Where the block sits (centre, sequence pixels from the centre of the image), for a bigger or
    /// smaller style that must stay above the safe zone. Omitted = unchanged.
    #[serde(default)]
    pub position: Option<Vec2>,
}
