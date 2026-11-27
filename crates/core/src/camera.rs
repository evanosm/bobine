//! Caméra 2D (0.6-0, lot C pour le rendu et l'interface). Reprise de V7 (`core/motion.rs` du
//! tag `avant-refresh`), sans vraie 3D (décision V7, IDEAS.md).
//!
//! **Où vit la caméra** : c'est un CLIP (`ClipSource::Camera`) sur une piste vidéo, posé par
//! `AddCamera`. Choix : son cadre s'anime avec les keyframes ordinaires du clip (une seule
//! grammaire, `SetKeyframe`) : `position` = point regardé (décalage depuis le centre du cadre),
//! `scale` = ZOOM (2 = tout paraît deux fois plus grand), `rotation` = roulis. Plusieurs clips
//! caméra se suivent sur la timeline (une coupe d'un plan à l'autre) ; elle peut avoir un parent
//! (caméra « sur rail » d'un nul) et des comportements (caméra à main = tremblement).
//!
//! **Ce qu'elle cadre** : chaque piste vidéo SOUS la sienne (index plus grand, l'ordre
//! d'affichage met la piste du haut en premier). Les pistes au-dessus d'elle restent fixées à
//! l'écran (titres, logo), comme un calque marqué `screen_fixed`. Une seule caméra à la fois :
//! la plus haute des pistes affichées.
//!
//! **Parallaxe (2,5D, sans perspective)** : chaque calque a une profondeur
//! (`CameraLink.depth`). Facteur `f = 1 / (1 + depth)` : 0 = suit la caméra (défaut), 1 = deux
//! fois moins, 3 = quatre fois moins, négatif = premier plan (jusqu'à 4 fois plus). Le
//! déplacement est multiplié par `f`, le zoom élevé à la puissance `f`, le roulis entier (sinon
//! les plans se cisaillent).
//!
//! Le rendu applique `layer_frame` APRÈS la chaîne des parents (`Placement.parent`) : même
//! similitude (`ParentFrame`), donc `parent.then(camera)` suffit.

use crate::apply::{GraphicPlacement, active_mut, add_graphic_clip, clip, locate, update_clip};
use crate::command::EditMode;
use crate::error::CommandError;
use crate::ids::{ClipId, TrackId};
use crate::model::{Clip, ClipSource, Project, Sequence, Track, TrackKind, Vec2};
use crate::parenting::{ParentFrame, chain_at};
use crate::time::Flicks;
use crate::transitions::{TrackMoment, moment_at};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Profondeur de parallaxe : bornes.
pub const MIN_DEPTH: f32 = -0.75;
pub const MAX_DEPTH: f32 = 50.0;
/// Zoom d'une caméra (`scale` de son clip) : bornes.
pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 100.0;

/// How a layer sees the 2D camera (0.6). Default: it follows the camera, at depth 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CameraLink {
    /// Fixed to the screen: the camera does not move it (titles, logo).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub screen_fixed: bool,
    /// Parallax depth, -0.75 to 50: 0 = moves with the camera, 1 = half as much, 3 = a
    /// quarter, negative = foreground (moves more). No perspective.
    #[serde(default)]
    pub depth: f32,
}

impl CameraLink {
    pub fn is_default(&self) -> bool {
        *self == CameraLink::default()
    }

    /// Part du mouvement de la caméra que voit ce calque.
    pub fn parallax(&self) -> f32 {
        1.0 / (1.0 + self.depth)
    }
}

/// Problème d'un réglage reçu.
pub fn link_problem(link: &CameraLink) -> Option<String> {
    (!(link.depth.is_finite() && (MIN_DEPTH..=MAX_DEPTH).contains(&link.depth)))
        .then(|| format!("camera depth must be between {MIN_DEPTH} and {MAX_DEPTH}"))
}

// ---------------------------------------------------------------------------------------
// Évaluation
// ---------------------------------------------------------------------------------------

/// Le cadre de la caméra dans la scène à un instant : point regardé, zoom, roulis (degrés,
/// sens horaire). Parents et comportements compris.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraView {
    pub position: Vec2,
    pub zoom: f32,
    pub rotation: f32,
}

/// La caméra qui cadre l'image à `time`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveCamera {
    /// Index de sa piste : seules les pistes vidéo d'index plus grand sont cadrées.
    pub track: usize,
    pub clip: ClipId,
    pub view: CameraView,
}

fn camera_at(track: &Track, time: Flicks) -> Option<&Clip> {
    track.clips.iter().find(|c| {
        c.enabled
            && matches!(c.source, ClipSource::Camera)
            && c.timeline_start <= time
            && time < c.end()
    })
}

/// Cadre d'un clip caméra à `time` : son transform et ses comportements, puis ses parents.
pub fn view_of(sequence: &Sequence, camera: &Clip, time: Flicks) -> CameraView {
    let local = time - camera.timeline_start;
    let t = &camera.props.transform;
    let shake = crate::behaviors::motion_at(camera, local);
    let position = t.position.value_at(local);
    let zoom = (t.scale.value_at(local) * shake.scale).clamp(MIN_ZOOM, MAX_ZOOM);
    // Le cadre est un objet de la scène : position, taille 1/zoom, roulis. Ses parents le
    // déplacent comme n'importe quel calque.
    let own = ParentFrame {
        offset: Vec2 {
            x: position.x + shake.dx,
            y: position.y + shake.dy,
        },
        scale: 1.0 / zoom,
        rotation: t.rotation.value_at(local) + shake.rotation,
    };
    let world = own.then(chain_at(sequence, camera, time));
    CameraView {
        position: world.offset,
        zoom: (1.0 / world.scale).clamp(MIN_ZOOM, MAX_ZOOM),
        rotation: world.rotation,
    }
}

/// La caméra active à `time` : la plus haute des pistes vidéo affichées qui en joue une. Sur
/// une transition posée entre deux clips caméra, le cadre passe de l'un à l'autre
/// (`blend_views`, easing de la transition).
pub fn active_camera(sequence: &Sequence, time: Flicks) -> Option<ActiveCamera> {
    sequence
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == TrackKind::Video && !t.muted)
        .find_map(|(index, track)| camera_on(sequence, index, track, time))
}

fn camera_on(
    sequence: &Sequence,
    index: usize,
    track: &Track,
    time: Flicks,
) -> Option<ActiveCamera> {
    if let Some(TrackMoment::Transition {
        transition,
        from,
        to,
        progress,
    }) = moment_at(track, time)
        && matches!(from.source, ClipSource::Camera)
        && matches!(to.source, ClipSource::Camera)
    {
        let t = crate::animation::ease(transition.easing, progress);
        // Le clip nommé est celui qui joue à cet instant hors transition (coupe au milieu).
        let current = if time < to.timeline_start { from } else { to };
        return Some(ActiveCamera {
            track: index,
            clip: current.id.clone(),
            view: blend_views(
                &view_of(sequence, from, time),
                &view_of(sequence, to, time),
                t,
            ),
        });
    }
    let camera = camera_at(track, time)?;
    Some(ActiveCamera {
        track: index,
        clip: camera.id.clone(),
        view: view_of(sequence, camera, time),
    })
}

/// Cadre entre deux caméras à la part `t` (0 = `a`, 1 = `b`, déjà passée par l'easing) :
/// point regardé et roulis en ligne droite, zoom sur une échelle logarithmique (passer de 1 à 4
/// semble aussi régulier que de 1 à 2 puis de 2 à 4). Même formule que `blendViews` (TS).
pub fn blend_views(a: &CameraView, b: &CameraView, t: f32) -> CameraView {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    CameraView {
        position: Vec2 {
            x: lerp(a.position.x, b.position.x),
            y: lerp(a.position.y, b.position.y),
        },
        zoom: (a.zoom.ln() + (b.zoom.ln() - a.zoom.ln()) * t)
            .exp()
            .clamp(MIN_ZOOM, MAX_ZOOM),
        rotation: lerp(a.rotation, b.rotation),
    }
}

/// Ce que la caméra fait à un calque qui la suit : la similitude à appliquer APRÈS ses parents
/// (identité pour un calque fixé à l'écran). Profondeur comprise.
pub fn layer_frame(view: &CameraView, link: &CameraLink) -> ParentFrame {
    if link.screen_fixed {
        return ParentFrame::IDENTITY;
    }
    let f = link.parallax();
    let seen = ParentFrame {
        offset: Vec2 {
            x: view.position.x * f,
            y: view.position.y * f,
        },
        scale: view.zoom.powf(-f),
        rotation: view.rotation,
    };
    seen.inverse().unwrap_or(ParentFrame::IDENTITY)
}

/// Le repère de caméra d'un clip de la piste `track` à `time` (identité s'il n'est pas sous
/// la caméra active, s'il est fixé à l'écran ou si c'est un calque d'effets). Ce que le rendu
/// compose après `chain_at`.
pub fn frame_for(sequence: &Sequence, track: usize, clip: &Clip, time: Flicks) -> ParentFrame {
    camera_frame(active_camera(sequence, time).as_ref(), track, clip)
}

/// `frame_for` quand la caméra active est déjà évaluée (une fois par image au rendu).
///
/// Un calque d'effets ne suit PAS la caméra : il traite l'image composée dessous, déjà cadrée ;
/// le déplacer encore décalerait tout ce qui est sous lui (choix du lot 0.6-C).
pub fn camera_frame(camera: Option<&ActiveCamera>, track: usize, clip: &Clip) -> ParentFrame {
    match camera {
        Some(camera) if track > camera.track && !matches!(clip.source, ClipSource::Adjustment) => {
            layer_frame(&camera.view, &clip.props.camera)
        }
        _ => ParentFrame::IDENTITY,
    }
}

// ---------------------------------------------------------------------------------------
// Validation (invariants)
// ---------------------------------------------------------------------------------------

/// Problème caméra d'un clip reçu : un clip caméra est sur une piste vidéo, sans effet ni
/// réglage de caméra, avec un zoom borné ; aucun clip n'a pour parent une caméra (ni un calque
/// d'effets) : la caméra ne se cadre pas elle-même, aucun cycle caméra ↔ parent.
pub(crate) fn clip_problem(sequence: &Sequence, track: &Track, clip: &Clip) -> Option<String> {
    if let Some(problem) = link_problem(&clip.props.camera) {
        return Some(problem);
    }
    if let Some(parent) = &clip.props.parent
        && let Some(found) = crate::parenting::find_clip(sequence, parent)
        && matches!(found.source, ClipSource::Camera | ClipSource::Adjustment)
    {
        return Some(format!(
            "clip {}: a camera or an effect layer cannot be a parent",
            clip.id
        ));
    }
    if !matches!(clip.source, ClipSource::Camera) {
        return None;
    }
    if track.kind != TrackKind::Video {
        return Some("a camera is on a video track".into());
    }
    if !clip.props.effects.is_empty() || !clip.props.camera.is_default() {
        return Some("a camera has no effects and no camera setting of its own".into());
    }
    let zooms = crate::animation::anim_values(&clip.props.transform.scale);
    if zooms
        .into_iter()
        .any(|z| !(z.is_finite() && (MIN_ZOOM..=MAX_ZOOM).contains(z)))
    {
        return Some(format!(
            "a camera zoom (scale) must be between {MIN_ZOOM} and {MAX_ZOOM}"
        ));
    }
    None
}

// ---------------------------------------------------------------------------------------
// Commandes
// ---------------------------------------------------------------------------------------

/// Add a 2D camera (0.6) on a video track: it frames every video track BELOW its own (tracks
/// above stay fixed to the screen). Animate it with `SetKeyframe` on the camera clip:
/// `position` = point looked at (offset from the frame center), `scale` = zoom (2 = twice
/// closer), `rotation` = roll. Example, slow zoom on the speaker: AddCamera, then scale
/// keyframes 1 → 1.2 over the clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddCamera {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    /// A video track with room at `at`, above the tracks to frame.
    pub track: TrackId,
    /// Timeline position (snapped to the nearest frame).
    pub at: Flicks,
    /// Default: the project still image duration (5 s).
    pub duration: Option<Flicks>,
}

/// How clips see the camera (0.6): fixed to the screen, or following it at a parallax depth
/// (-0.75 to 50; 0 = with the camera, 1 = half as much, negative = foreground). Omitted fields
/// are left unchanged. Example, a far background: `{clips: ["sky"], screen_fixed: null,
/// depth: 3}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetCameraLink {
    pub clips: Vec<ClipId>,
    pub screen_fixed: Option<bool>,
    pub depth: Option<f32>,
}

pub(crate) fn add_camera(project: &mut Project, c: &AddCamera) -> Result<(), CommandError> {
    let place = GraphicPlacement {
        id: &c.id,
        track: &c.track,
        at: c.at,
        duration: c.duration,
        position: None,
        mode: EditMode::Free,
    };
    add_graphic_clip(project, place, ClipSource::Camera)
}

pub(crate) fn set_camera_link(
    project: &mut Project,
    c: &SetCameraLink,
) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    let seq = active_mut(project)?;
    for id in &c.clips {
        let (t, _) = locate(seq, id)?;
        let target = clip(seq, id)?;
        if seq.tracks[t].kind != TrackKind::Video
            || matches!(target.source, ClipSource::Camera | ClipSource::Adjustment)
        {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "a clip on a video track (not a camera nor an effect layer)".into(),
            });
        }
        let mut link = target.props.camera;
        if let Some(fixed) = c.screen_fixed {
            link.screen_fixed = fixed;
        }
        if let Some(depth) = c.depth {
            link.depth = depth;
        }
        if let Some(problem) = link_problem(&link) {
            return Err(CommandError::out_of_range("depth", problem));
        }
        update_clip(seq, id, |clip| clip.props.camera = link)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    fn view(x: f32, zoom: f32) -> CameraView {
        CameraView {
            position: Vec2 { x, y: 0.0 },
            zoom,
            rotation: 0.0,
        }
    }

    /// Valeurs de référence COMMUNES avec `camera.test.ts` (`blendViews`).
    #[test]
    fn blend_views_matches_the_viewer_reference_values() {
        let a = CameraView {
            position: Vec2 { x: 120.0, y: -40.0 },
            zoom: 1.5,
            rotation: 10.0,
        };
        let b = CameraView {
            position: Vec2 { x: -60.0, y: 80.0 },
            zoom: 6.0,
            rotation: -20.0,
        };
        let v = blend_views(&a, &b, 0.3);
        assert!(close(v.position, Vec2 { x: 66.0, y: -4.0 }));
        assert!((v.zoom - 2.273575).abs() < 1e-4, "{}", v.zoom);
        assert!((v.rotation - 1.0).abs() < 1e-4);
    }
    #[test]
    fn the_point_looked_at_comes_to_the_center() {
        let frame = layer_frame(&view(100.0, 2.0), &CameraLink::default());
        assert!(close(frame.apply(Vec2 { x: 100.0, y: 0.0 }), Vec2::ZERO));
        // Zoom 2 : un point à 10 px du point regardé est à 20 px du centre.
        assert!(close(
            frame.apply(Vec2 { x: 110.0, y: 0.0 }),
            Vec2 { x: 20.0, y: 0.0 }
        ));
    }

    #[test]
    fn a_far_layer_moves_less_and_a_screen_fixed_layer_not_at_all() {
        let pan = view(100.0, 1.0);
        let near = layer_frame(&pan, &CameraLink::default()).apply(Vec2::ZERO);
        let far = layer_frame(
            &pan,
            &CameraLink {
                screen_fixed: false,
                depth: 1.0,
            },
        )
        .apply(Vec2::ZERO);
        assert!(close(near, Vec2 { x: -100.0, y: 0.0 }));
        assert!(close(far, Vec2 { x: -50.0, y: 0.0 }));
        let fixed = CameraLink {
            screen_fixed: true,
            depth: 0.0,
        };
        assert!(layer_frame(&pan, &fixed).is_identity());
    }

    #[test]
    fn a_far_layer_zooms_less() {
        let zoom = view(0.0, 4.0);
        let far = layer_frame(
            &zoom,
            &CameraLink {
                screen_fixed: false,
                depth: 1.0,
            },
        );
        assert!((far.scale - 2.0).abs() < 1e-4);
    }

    #[test]
    fn depth_out_of_range_is_refused() {
        let bad = CameraLink {
            screen_fixed: false,
            depth: -1.0,
        };
        assert!(link_problem(&bad).is_some());
        let nan = CameraLink {
            screen_fixed: false,
            depth: f32::NAN,
        };
        assert!(link_problem(&nan).is_some());
    }

    /// Valeurs de référence COMMUNES avec `ui/src/project/camera.test.ts` (overlay du viewer) :
    /// caméra regardant (120, -40), zoom 1,5, roulis 10°, le point (200, 50) à trois profondeurs.
    #[test]
    fn layer_frame_matches_the_viewer_reference_values() {
        let view = CameraView {
            position: Vec2 { x: 120.0, y: -40.0 },
            zoom: 1.5,
            rotation: 10.0,
        };
        let cases = [
            (
                0.0,
                Vec2 {
                    x: 141.6194,
                    y: 112.1113,
                },
                1.5,
            ),
            (
                1.0,
                Vec2 {
                    x: 183.7466,
                    y: 54.6552,
                },
                1.2247,
            ),
            (
                -0.5,
                Vec2 {
                    x: -37.8406,
                    y: 303.6846,
                },
                2.25,
            ),
        ];
        for (depth, expected, scale) in cases {
            let link = CameraLink {
                screen_fixed: false,
                depth,
            };
            let frame = layer_frame(&view, &link);
            let seen = frame.apply(Vec2 { x: 200.0, y: 50.0 });
            assert!(
                (seen.x - expected.x).abs() < 1e-2 && (seen.y - expected.y).abs() < 1e-2,
                "profondeur {depth} : {seen:?}"
            );
            assert!((frame.scale - scale).abs() < 1e-3);
            assert!((frame.rotation + 10.0).abs() < 1e-4);
        }
    }
}
