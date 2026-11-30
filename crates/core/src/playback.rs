//! Ce qu'on voit et ce qu'on entend à un instant de la séquence.
//!
//! Fonctions pures, sans décodage ni GPU : le lecteur (`crates/app/src/player.rs`) et,
//! plus tard, l'export (M4) les appellent pour savoir quels clips rendre, avec quelles
//! propriétés. Le rendu suit ainsi exactement le modèle, et c'est testable sans média.

use crate::animation::ease;
use crate::autolayout::{LayoutMeasure, Layouts, layouts_at};
use crate::behaviors::motion_at;
use crate::camera::{ActiveCamera, active_camera, camera_frame};
use crate::clip_effects::{ImageEffect, evaluate_stack};
use crate::crop::Crop;
use crate::graphics::TextSource;
use crate::ids::{ClipId, MediaId, TrackId};
use crate::model::{Clip, ClipSource, Sequence, Track, TrackKind, Vec2};
use crate::parenting::{ParentFrame, chain_with_layouts};
use crate::shapes::{ShapeFrame, shape_at};
use crate::text_animators::{AnimatorFrame, PathFrame, active_animators, evaluate_path};
use crate::time::Flicks;
use crate::transitions::{
    TrackMoment, Transition, TransitionDirection, TransitionKind, crossfade_gains, moment_at,
    play_span,
};

/// Ce que montre un calque : une image d'un fichier, ou un dessin de Bobine (V3).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // le texte pèse bien plus que le reste : même raison que `ClipSource`
pub enum LayerContent {
    Media {
        media: MediaId,
        /// Calque d'un SVG (0.6-D) dessiné seul, `None` = toute l'image.
        svg_layer: Option<u32>,
        /// Instant à afficher dans le fichier source.
        source_time: Flicks,
        /// Mélange d'images (0.6.5, `Clip::blends_frames`) : fin de la matière du clip (temps du
        /// média, exclue). Le rendu mêle l'image courante et la suivante si celle-ci est avant
        /// cette fin (`player::retime_blend`), au lecteur comme à l'export. `None` : image seule.
        blend_until: Option<Flicks>,
    },
    /// Texte, avec sa révélation (0 à 1) évaluée à l'instant demandé.
    Text {
        text: TextSource,
        reveal: f32,
        /// Animateurs actifs (0.3), évalués à l'instant demandé.
        animators: Vec<AnimatorFrame>,
        /// Tracé évalué (0.3), si le texte suit un tracé.
        path: Option<PathFrame>,
    },
    /// Calque d'effets (0.6-F) : aucune image. Ses `effects` (et son mouvement : position,
    /// échelle, rotation, tremblements) s'appliquent à l'image composée de tout ce qui est
    /// dessiné avant lui, c'est-à-dire sous sa piste ; son opacité dose le mélange.
    Adjustment,
    /// Forme (0.6-B), évaluée à l'instant demandé (tracé, peintures, trim path).
    Shape(ShapeFrame),
}

/// Un calque vidéo à composer, avec ses propriétés évaluées à l'instant demandé.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoLayer {
    pub clip: ClipId,
    pub content: LayerContent,
    /// 0.0 = transparent, 1.0 = opaque (keyframes × fondus × transition).
    pub opacity: f32,
    /// Décalage du centre par rapport au centre de la séquence, en pixels de séquence.
    pub position: Vec2,
    pub scale: f32,
    /// Facteurs de largeur et de hauteur (V7), multipliés par `scale`.
    pub scale_xy: Vec2,
    /// Degrés, sens horaire.
    pub rotation: f32,
    /// Pivot de l'échelle et de la rotation, décalé du centre du clip, en pixels de la source.
    pub anchor: Vec2,
    /// Recadrage et coins arrondis (V4), plus celui d'un balayage en cours.
    pub crop: Crop,
    /// Mélange vers une couleur (fondu au noir ou au blanc d'une transition, V4) :
    /// `[r, g, b, quantité]`, quantité 0 = image inchangée.
    pub tint: [f32; 4],
    /// Flou gaussien d'une transition Flou : rayon en pixels de séquence, 0 = aucun.
    pub blur: f32,
    /// Repère de la chaîne des parents (0.5), appliqué APRÈS le placement du calque.
    /// Identité sans parent.
    pub parent: ParentFrame,
    /// Effets d'image de la pile du clip (0.5), évalués, dans l'ordre, appliqués aux pixels du clip
    /// (avant le repère des parents). Vide = dessin direct.
    pub effects: Vec<ImageEffect>,
    /// Masques évalués (0.6), dans l'ordre : repère du calque (pixels de séquence à l'échelle 1,
    /// origine au centre du calque ; le cadre pour un calque d'effets). Vide = aucun.
    pub masks: Vec<crate::masks::MaskFrame>,
    /// Rogner au cadre des groupes ancêtres (0.6-G), du plus proche au plus lointain : le rendu
    /// masque tout ce qui sort de l'une de ces zones (intersection). Vide : aucune.
    pub clip_boxes: Vec<ClipBox>,
    /// Calque d'une transition en cours (les deux côtés). Le viewer limite alors l'effet au cadre.
    pub in_transition: bool,
    /// Mode de fusion avec ce qui est dessous (P2).
    pub blend_mode: crate::model::BlendMode,
}

/// Zone d'un groupe « rogner au cadre » (0.6-G) : rectangle centré sur l'origine du repère du
/// groupe, coins arrondis comme son fond. Le rendu la masque au pixel (shader), quel que soit le
/// placement du calque : rotation, ancre, étirement compris.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipBox {
    pub half: Vec2,
    /// Rayon des coins, pixels du repère du groupe (au plus la moitié du petit côté).
    pub radius: f32,
    /// Repère du PARENT du calque (celui de sa `position`) → repère du groupe : identité pour le
    /// groupe direct, placement des groupes intermédiaires pour un groupe plus haut.
    pub to_box: ParentFrame,
}

impl VideoLayer {
    /// Agrandissement total à l'écran (échelle, échelle X/Y, parents) : la résolution à
    /// laquelle dessiner un texte ou une forme pour qu'ils restent nets.
    pub fn raster_scale(&self) -> f32 {
        self.scale * self.scale_xy.x.max(self.scale_xy.y) * self.parent.scale.abs()
    }
}

/// Une source audio à mixer à l'instant demandé.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSource {
    pub clip: ClipId,
    pub track: TrackId,
    pub media: MediaId,
    /// Index du flux audio dans le fichier source.
    pub audio_stream: u32,
    pub source_time: Flicks,
    /// Gain linéaire (0 dB = 1.0), fondus et transitions compris.
    pub gain: f32,
}

/// Durée des micro-fondus anti-clic aux bords des clips audio (V4).
pub const MICRO_FADE: Flicks = Flicks(crate::time::FLICKS_PER_SECOND * 3 / 1000);

/// Ce qu'il faut pour évaluer le calque d'un clip d'une piste à un instant.
#[derive(Clone, Copy)]
struct LayerContext<'a> {
    sequence: &'a Sequence,
    track: &'a Track,
    /// Index de la piste dans `sequence.tracks` (la caméra cadre les index plus grands).
    index: usize,
    camera: Option<&'a ActiveCamera>,
    /// Places de l'autolayout à cet instant (0.6-G).
    layouts: &'a Layouts,
    time: Flicks,
}

/// Calques visibles à `time`, **du dessous vers le dessus** (ordre de dessin).
/// Les pistes sont rangées dans l'ordre d'affichage : la plus haute à l'écran passe
/// au-dessus (knowledge/03). Une piste masquée (`muted`) ou un clip désactivé ne sont pas rendus.
/// Sans transition en cours, un clip donne un calque ; pendant une, deux.
pub fn video_layers_at(sequence: &Sequence, time: Flicks) -> Vec<VideoLayer> {
    video_layers_measured(sequence, time, &mut crate::autolayout::Estimate)
}

/// `video_layers_at` avec les mesures de l'appelant (texte, médias) pour l'autolayout (0.6-G) :
/// le lecteur et l'export passent par ici, avec les mêmes mesures.
pub fn video_layers_measured(
    sequence: &Sequence,
    time: Flicks,
    measure: &mut dyn LayoutMeasure,
) -> Vec<VideoLayer> {
    let layouts = layouts_at(sequence, time, measure);
    let mut layers: Vec<VideoLayer> = Vec::new();
    // Caméra 2D (0.6-C) : évaluée une fois pour toute l'image.
    let camera = active_camera(sequence, time);
    // Pistes parcourues de haut en bas (ordre d'affichage), dessinées de bas en haut : on
    // empile chaque piste à l'envers, puis on retourne tout à la fin.
    for (index, track) in sequence
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == TrackKind::Video && !t.muted)
    {
        let at = LayerContext {
            sequence,
            track,
            index,
            camera: camera.as_ref(),
            layouts: &layouts,
            time,
        };
        match moment_at(track, time) {
            Some(TrackMoment::Clip(clip)) => layers.extend(layer_for(&at, clip)),
            Some(TrackMoment::Transition {
                transition,
                from,
                to,
                progress,
            }) => {
                let eased = ease(transition.easing, progress);
                let size = (sequence.width as f32, sequence.height as f32);
                // Un nul (0.5) n'a pas de calque : seul l'autre côté de la transition est dessiné.
                match (layer_for(&at, from), layer_for(&at, to)) {
                    (Some(mut outgoing), Some(mut incoming)) => {
                        apply_transition(transition, eased, size, &mut outgoing, &mut incoming);
                        outgoing.in_transition = true;
                        incoming.in_transition = true;
                        // Ordre inverse (retourné à la fin) : celui qui arrive est dessiné au-dessus.
                        layers.push(incoming);
                        layers.push(outgoing);
                    }
                    (outgoing, incoming) => layers.extend(incoming.into_iter().chain(outgoing)),
                }
            }
            None => {}
        }
    }
    layers.retain(|layer| layer.opacity > 0.0);
    layers.reverse();
    for stack in &layouts.stacks {
        restack(&mut layers, stack);
    }
    layers
}

/// Le calque d'un clip à `time` (éventuellement hors du clip, dans les poignées d'une
/// transition : les valeurs aux bords sont prolongées).
/// `None` pour un objet nul (0.5) ou une caméra (0.6) : ils ne sont jamais dessinés. Un groupe
/// (0.6-G) ne dessine que son fond ; un enfant rangé est décalé à sa place (`layouts`).
fn layer_for(at: &LayerContext, clip: &Clip) -> Option<VideoLayer> {
    let LayerContext {
        sequence,
        track,
        time,
        layouts,
        ..
    } = *at;
    if layouts.hidden.contains(&clip.id) {
        return None;
    }
    let local = time - clip.timeline_start;
    let content = match &clip.source {
        // Un nul et une caméra n'ont pas de pixels (la caméra cadre les autres calques).
        ClipSource::Null | ClipSource::Camera => return None,
        // Groupe (0.6-G) : un rectangle de la taille de sa boîte, s'il a un fond.
        ClipSource::Group(group) => {
            let background = group.background.as_ref()?;
            let size = layouts.sizes.get(&clip.id).copied()?;
            LayerContent::Shape(background_frame(background, size, local))
        }
        // Calque d'effets (0.6-F) : sa pile s'applique à l'image composée dessous.
        ClipSource::Adjustment => LayerContent::Adjustment,
        // Forme (0.6-B) : son tracé évalué, dessiné par `editor-graphics`.
        ClipSource::Shape(shape) => LayerContent::Shape(shape_at(shape, local)),
        ClipSource::Media { id } => LayerContent::Media {
            media: id.clone(),
            svg_layer: clip.props.svg_layer,
            // Vitesse constante (V4).
            source_time: clip.source_time_at(local),
            blend_until: clip.blends_frames().then(|| clip.material_range().1),
        },
        ClipSource::Text(text) => LayerContent::Text {
            reveal: text.reveal.value_at(local).clamp(0.0, 1.0),
            animators: {
                // Mot actif d'un sous-titre : des animateurs de plus, après ceux de l'utilisateur.
                let mut frames = active_animators(&text.animators, local);
                if let Some(caption) = &text.caption {
                    frames.extend(crate::captions::highlight_frames(caption, local));
                }
                frames
            },
            path: text.path.as_ref().map(|p| evaluate_path(p, local)),
            text: text.as_ref().clone(),
        },
    };
    let opacity = clip.props.opacity.value_at(local).clamp(0.0, 1.0) * clip.fade_factor(local);
    let t = &clip.props.transform;
    // Pile d'effets (0.5) : les effets de mouvement (tremblement, zoom d'impact, transformer)
    // s'ajoutent au rendu par-dessus le cadre du clip (FX-0 : jamais dans ses props), le reste se
    // dessine.
    // Ordre (décision 8 de la 0.6) : effets du clip, puis ceux de sa piste (0.6-F, temps local
    // du clip). Un calque d'effets n'a pas de pixels à lui : la pile de sa piste ne le touche pas.
    let (mut motion, mut effects) = evaluate_stack(&clip.props.effects, local, sequence.fps);
    if !matches!(clip.source, ClipSource::Adjustment) && !track.effects.is_empty() {
        let (track_motion, track_effects) = evaluate_stack(&track.effects, local, sequence.fps);
        motion = motion.then(track_motion);
        effects.extend(track_effects);
    }
    // Comportements (0.6-B) : eux aussi s'ajoutent au transform propre, avant les parents. Même
    // calcul dans l'overlay du viewer (`ui/src/project/behaviors.ts`).
    let behavior = motion_at(clip, local);
    // Place donnée par l'autolayout (0.6-G) : ses keyframes de position s'y ajoutent.
    let slot = layouts.offset(&clip.id);
    let position = t.position.value_at(local);
    let mut layer = VideoLayer {
        // Parents d'abord (places de l'autolayout comprises), caméra ensuite (0.6-C) : le calque
        // est posé dans la scène, puis vu.
        parent: chain_with_layouts(sequence, clip, time, layouts)
            .then(camera_frame(at.camera, at.index, clip)),
        clip: clip.id.clone(),
        content,
        // Groupes (0.6-G) : l'opacité de chaque groupe parent passe à ses enfants.
        opacity: opacity * motion.opacity.clamp(0.0, 1.0) * groups_opacity(sequence, clip, time),
        position: Vec2 {
            x: slot.x + position.x + motion.dx + behavior.dx,
            y: slot.y + position.y + motion.dy + behavior.dy,
        },
        scale: t.scale.value_at(local) * motion.scale * behavior.scale,
        scale_xy: t.scale_xy.value_at(local),
        rotation: t.rotation.value_at(local) + motion.rotation + behavior.rotation,
        anchor: t.anchor,
        crop: clip.props.crop,
        tint: [0.0; 4],
        blur: 0.0,
        effects,
        // Un masque qui suit un clip (nul d'une zone suivie) : le repère de ce clip, caméra
        // comprise comme pour un enfant de ce clip sur la piste du calque.
        masks: crate::masks::active_masks_following(&clip.props.masks, local, &|parent| {
            crate::masks::follow_frame(sequence, parent, time)
                .map(|f| f.then(camera_frame(at.camera, at.index, clip)))
        }),
        clip_boxes: Vec::new(),
        in_transition: false,
        blend_mode: clip.props.blend_mode,
    };
    clip_to_groups(sequence, clip, layouts, time, &mut layer);
    Some(layer)
}

/// Produit des opacités (fondus compris) des groupes parents d'un clip (0.6-G), 1 sans groupe.
fn groups_opacity(sequence: &Sequence, clip: &Clip, time: Flicks) -> f32 {
    let mut product = 1.0;
    let mut next = clip.props.parent.clone();
    for _ in 0..crate::parenting::MAX_DEPTH {
        let Some(id) = next else { break };
        let Some(parent) = crate::parenting::find_clip(sequence, &id) else {
            break;
        };
        if matches!(parent.source, ClipSource::Group(_)) {
            let local = (time - parent.timeline_start).clamp(Flicks::ZERO, parent.duration);
            product *=
                parent.props.opacity.value_at(local).clamp(0.0, 1.0) * parent.fade_factor(local);
        }
        next = parent.props.parent.clone();
    }
    product
}

/// « Rogner au cadre » des groupes (0.6-G) : la boîte de CHAQUE groupe ancêtre qui rogne, coins
/// arrondis de son fond compris, devient une zone de masque du calque (`clip_boxes`, appliquées
/// au pixel par le rendu, enfant tourné, ancré ou étiré compris) : un groupe rogné dans un groupe
/// rogné donne l'intersection des deux. Un enfant droit entièrement hors de la boîte de son
/// groupe direct n'est pas dessiné.
fn clip_to_groups(
    sequence: &Sequence,
    clip: &Clip,
    layouts: &Layouts,
    time: Flicks,
    layer: &mut VideoLayer,
) {
    // `frame` envoie le repère du parent du calque dans celui du parent en cours de la chaîne.
    let mut frame = ParentFrame::IDENTITY;
    let mut next = clip.props.parent.clone();
    for _ in 0..crate::parenting::MAX_DEPTH {
        let Some(id) = next else { break };
        let Some(parent) = crate::parenting::find_clip(sequence, &id) else {
            break;
        };
        if let Some(clip_box) = group_clip_box(parent, layouts, time) {
            layer.clip_boxes.push(ClipBox {
                to_box: frame,
                ..clip_box
            });
        }
        let local = (time - parent.timeline_start).clamp(Flicks::ZERO, parent.duration);
        let mut own = ParentFrame::of_clip(parent, local);
        let slot = layouts.offset(&parent.id);
        own.offset.x += slot.x;
        own.offset.y += slot.y;
        frame = frame.then(own);
        next = parent.props.parent.clone();
    }
    hide_if_outside(clip, layouts, layer);
}

/// Zone de « rogner au cadre » d'un groupe dans son propre repère, `None` s'il ne rogne pas.
fn group_clip_box(group: &Clip, layouts: &Layouts, time: Flicks) -> Option<ClipBox> {
    let ClipSource::Group(source) = &group.source else {
        return None;
    };
    if !source.layout.as_ref().is_some_and(|l| l.clip) {
        return None;
    }
    let box_size = layouts.sizes.get(&group.id)?;
    let half = Vec2 {
        x: box_size.x.max(0.0) / 2.0,
        y: box_size.y.max(0.0) / 2.0,
    };
    let radius = source.background.as_ref().map_or(0.0, |b| {
        b.corner_radius
            .value_at(time - group.timeline_start)
            .max(0.0)
    });
    Some(ClipBox {
        half,
        radius: radius.min(half.x.min(half.y)),
        to_box: ParentFrame::IDENTITY,
    })
}

/// Enfant droit (sans rotation ni ancre) entièrement hors de la boîte de son groupe DIRECT :
/// rien à dessiner.
fn hide_if_outside(clip: &Clip, layouts: &Layouts, layer: &mut VideoLayer) {
    let Some(first) = layer.clip_boxes.first() else {
        return;
    };
    if !first.to_box.is_identity() || layer.rotation.abs() > 1e-3 || layer.anchor != Vec2::ZERO {
        return;
    }
    let Some(raw) = layouts.raw.get(&clip.id) else {
        return;
    };
    let w = raw.x * (layer.scale * layer.scale_xy.x).abs() / 2.0;
    let h = raw.y * (layer.scale * layer.scale_xy.y).abs() / 2.0;
    let (p, q) = (layer.position, first.half);
    if p.x + w <= -q.x || p.x - w >= q.x || p.y + h <= -q.y || p.y - h >= q.y {
        layer.opacity = 0.0;
    }
}

/// Ce que fait une transition aux deux calques, à la progression `p` (easing appliqué).
/// `size` : taille de la séquence, pour les mouvements d'un cadre entier.
fn apply_transition(
    transition: &Transition,
    p: f32,
    size: (f32, f32),
    outgoing: &mut VideoLayer,
    incoming: &mut VideoLayer,
) {
    let motion = transition.direction.vector();
    // Distance d'un cadre entier dans la direction du mouvement.
    let travel = Vec2 {
        x: motion.x * size.0,
        y: motion.y * size.1,
    };
    let shift = |layer: &mut VideoLayer, k: f32| {
        layer.position.x += travel.x * k;
        layer.position.y += travel.y * k;
    };
    match transition.kind {
        TransitionKind::Crossfade => incoming.opacity *= p,
        TransitionKind::DipToBlack | TransitionKind::DipToWhite => {
            let color = if transition.kind == TransitionKind::DipToBlack {
                0.0
            } else {
                1.0
            };
            // Première moitié : l'image part vers la couleur ; seconde : elle en revient.
            if p < 0.5 {
                outgoing.tint = [color, color, color, p * 2.0];
                incoming.opacity = 0.0;
            } else {
                incoming.tint = [color, color, color, (1.0 - p) * 2.0];
                outgoing.opacity = 0.0;
            }
        }
        TransitionKind::Push => {
            shift(outgoing, p);
            shift(incoming, p - 1.0);
        }
        TransitionKind::Slide => shift(incoming, p - 1.0),
        TransitionKind::Zoom => {
            outgoing.scale *= 1.0 + p;
            incoming.scale *= 0.5 + 0.5 * p;
            incoming.opacity *= p;
        }
        TransitionKind::Blur => {
            // Le flou monte jusqu'au milieu puis redescend ; les deux images se fondent entre-temps.
            let radius = TRANSITION_BLUR * (1.0 - (2.0 * p - 1.0).abs());
            outgoing.blur = radius;
            incoming.blur = radius;
            incoming.opacity *= p;
        }
        TransitionKind::Wipe => {
            // Le bord avance dans le sens du mouvement : il découvre le clip qui arrive.
            let hidden = 1.0 - p;
            let crop = &mut incoming.crop;
            match transition.direction {
                TransitionDirection::Left => crop.left = crop.left.max(hidden),
                TransitionDirection::Right => crop.right = crop.right.max(hidden),
                TransitionDirection::Up => crop.top = crop.top.max(hidden),
                TransitionDirection::Down => crop.bottom = crop.bottom.max(hidden),
            }
            // Un recadrage total masque le calque (pas de division par zéro au shader).
            if crop.left + crop.right >= 0.999 || crop.top + crop.bottom >= 0.999 {
                incoming.opacity = 0.0;
            }
        }
    }
}

/// Rayon maximal (pixels de séquence) de la transition Flou, au milieu.
const TRANSITION_BLUR: f32 = 40.0;

/// Sources audibles à `time`. Si au moins une piste audio est en solo, seules les pistes
/// en solo sont entendues. Une piste coupée (`muted`) ou un clip désactivé sont muets.
/// Pendant un fondu enchaîné audio (V4), une piste donne deux sources.
pub fn audio_sources_at(sequence: &Sequence, time: Flicks) -> Vec<AudioSource> {
    audio_clips_in_range(sequence, time, time + Flicks(1))
        .into_iter()
        // Seuls les clips de fichiers ont du son (un texte n'est jamais sur une piste audio).
        .filter_map(|played| {
            let media = played.clip.media()?.clone();
            let local = time - played.clip.timeline_start;
            Some(AudioSource {
                clip: played.clip.id.clone(),
                track: played.track.clone(),
                media,
                audio_stream: played.clip.audio_stream,
                source_time: played.clip.source_time_at(local),
                gain: played.gain_at(time, false),
            })
        })
        .collect()
}

/// Un clip lu entre deux instants, avec la plage où il est lu (poignées des transitions
/// comprises) et ses fondus enchaînés.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayedClip {
    pub clip: Clip,
    pub track: TrackId,
    /// Début et fin de lecture sur la timeline (au-delà du clip pendant une transition).
    pub start: Flicks,
    pub end: Flicks,
    /// Fondus enchaînés audio : (début, durée) de la transition d'entrée et de sortie.
    pub crossfade_in: Option<(Flicks, Flicks)>,
    pub crossfade_out: Option<(Flicks, Flicks)>,
}

impl PlayedClip {
    /// Gain linéaire à `time` : volume (keyframes) × fondus × fondu enchaîné, et, si
    /// `micro_fades`, une rampe de 3 ms aux bords sans transition (anti-clic, V4).
    pub fn gain_at(&self, time: Flicks, micro_fades: bool) -> f32 {
        let clip = &self.clip;
        let local = time - clip.timeline_start;
        let mut gain = db_to_gain(clip.props.volume_db.value_at(local)) * clip.fade_factor(local);
        // Son coupé pendant une rampe de vitesse (E1, `SpeedSound::Mute`).
        gain *= clip.speed_sound_gain(local);
        let progress = |(start, duration): (Flicks, Flicks)| {
            ((time - start).0 as f64 / duration.0.max(1) as f64).clamp(0.0, 1.0) as f32
        };
        if let Some(window) = self.crossfade_in
            && time < window.0 + window.1
        {
            gain *= crossfade_gains(progress(window)).1;
        }
        if let Some(window) = self.crossfade_out
            && time >= window.0
        {
            gain *= crossfade_gains(progress(window)).0;
        }
        if micro_fades {
            let ramp =
                |distance: Flicks| (distance.0 as f64 / MICRO_FADE.0 as f64).clamp(0.0, 1.0) as f32;
            if self.crossfade_in.is_none() {
                gain *= ramp(time - self.start);
            }
            if self.crossfade_out.is_none() {
                gain *= ramp(self.end - time);
            }
        }
        gain
    }
}

/// Clips vidéo visibles entre `from` et `to` : sert à pré-ouvrir leurs décodeurs avant
/// qu'ils ne commencent (knowledge/03 : 2 s). Poignées des transitions comprises.
pub fn video_clips_in_range(sequence: &Sequence, from: Flicks, to: Flicks) -> Vec<PlayedClip> {
    let tracks = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.muted);
    clips_overlapping(tracks, from, to)
}

/// Clips audio audibles entre `from` et `to` (mute et solo pris en compte). Un arrêt sur
/// image (E1) n'a pas de son.
pub fn audio_clips_in_range(sequence: &Sequence, from: Flicks, to: Flicks) -> Vec<PlayedClip> {
    clips_overlapping(audible_tracks(sequence), from, to)
        .into_iter()
        .filter(|p| p.clip.props.speed != crate::speed::Speed::Freeze)
        .collect()
}

fn clips_overlapping<'a>(
    tracks: impl Iterator<Item = &'a Track>,
    from: Flicks,
    to: Flicks,
) -> Vec<PlayedClip> {
    let mut result = Vec::new();
    for track in tracks {
        for clip in track.clips.iter().filter(|c| c.enabled) {
            let (start, end) = play_span(track, clip);
            if start < to && end > from {
                // Fenêtre (début, durée) d'une transition de ce clip.
                let window = |t: &Transition| {
                    let cut = if t.from == clip.id {
                        clip.end()
                    } else {
                        clip.timeline_start
                    };
                    (cut - t.lead(), t.duration)
                };
                result.push(PlayedClip {
                    clip: clip.clone(),
                    track: track.id.clone(),
                    start,
                    end,
                    crossfade_in: track
                        .transitions
                        .iter()
                        .find(|t| t.to == clip.id)
                        .map(window),
                    crossfade_out: track
                        .transitions
                        .iter()
                        .find(|t| t.from == clip.id)
                        .map(window),
                });
            }
        }
    }
    result
}

/// Décibels → gain linéaire. −∞ dB (ou très bas) = silence.
pub fn db_to_gain(db: f32) -> f32 {
    if db <= -96.0 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

/// Pistes audio entendues, en tenant compte du mute et du solo.
// `impl Iterator<Item = &Track>` : « renvoie quelque chose qu'on peut parcourir », sans
// avoir à écrire le type exact (une chaîne de filtres).
fn audible_tracks(sequence: &Sequence) -> impl Iterator<Item = &Track> {
    let any_solo = sequence
        .tracks
        .iter()
        .any(|t| t.kind == TrackKind::Audio && t.solo);
    sequence
        .tracks
        .iter()
        .filter(move |t| t.kind == TrackKind::Audio && !t.muted && (!any_solo || t.solo))
}

impl VideoLayer {
    /// Un calque d'effets (0.6-F) : rien à décoder ni à dessiner, sa pile travaille l'image dessous.
    pub fn is_adjustment(&self) -> bool {
        matches!(self.content, LayerContent::Adjustment)
    }

    /// Le média affiché, `None` pour un texte ou une forme.
    pub fn media(&self) -> Option<&MediaId> {
        match &self.content {
            LayerContent::Media { media, .. } => Some(media),
            _ => None,
        }
    }
}

/// Le fond d'un groupe (0.6-G) à `local` : un rectangle à coins arrondis de la taille de sa
/// boîte, peint comme une forme (même dessin, `editor-graphics`).
fn background_frame(
    background: &crate::groups::GroupBackground,
    size: Vec2,
    local: Flicks,
) -> ShapeFrame {
    let radius = background.corner_radius.value_at(local).max(0.0);
    ShapeFrame {
        path: crate::shapes::rectangle_path(size, radius),
        fill: background.fill.clone(),
        stroke: background
            .stroke
            .as_ref()
            .map(|s| crate::shapes::StrokeFrame {
                paint: s.paint.clone(),
                width: s.width.value_at(local).max(0.0),
                join: s.join,
                cap: s.cap,
            }),
        trim_start: 0.0,
        trim_end: 1.0,
        trim_offset: 0.0,
    }
}

/// « Premier au-dessus » (0.6-G) : les calques des enfants d'un groupe reprennent les places
/// qu'ils occupaient entre eux, réordonnés pour que le premier de la mise en page soit dessiné en
/// dernier (au-dessus). Les autres calques ne bougent pas.
fn restack(layers: &mut [VideoLayer], order: &[ClipId]) {
    let places: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| order.contains(&l.clip))
        .map(|(i, _)| i)
        .collect();
    if places.len() < 2 {
        return;
    }
    let mut picked: Vec<VideoLayer> = places.iter().map(|&i| layers[i].clone()).collect();
    // Du dessous vers le dessus : le dernier de la mise en page d'abord.
    picked.sort_by_key(|l| {
        std::cmp::Reverse(
            order
                .iter()
                .position(|id| *id == l.clip)
                .unwrap_or(usize::MAX),
        )
    });
    for (slot, layer) in places.into_iter().zip(picked) {
        layers[slot] = layer;
    }
}
