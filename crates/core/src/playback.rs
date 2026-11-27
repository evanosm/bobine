//! Ce qu'on voit et ce qu'on entend à un instant de la séquence.
//!
//! Fonctions pures, sans décodage ni GPU : le lecteur (`crates/app/src/player.rs`) et,
//! plus tard, l'export (M4) les appellent pour savoir quels clips rendre, avec quelles
//! propriétés. Le rendu suit ainsi exactement le modèle, et c'est testable sans média.

use crate::animation::ease;
use crate::clip_effects::{ImageEffect, evaluate_stack};
use crate::crop::Crop;
use crate::graphics::TextSource;
use crate::ids::{ClipId, MediaId, TrackId};
use crate::model::{Clip, ClipSource, Sequence, Track, TrackKind, Vec2};
use crate::parenting::{ParentFrame, chain_at};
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
        /// Instant à afficher dans le fichier source.
        source_time: Flicks,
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

/// Calques visibles à `time`, **du dessous vers le dessus** (ordre de dessin).
/// Les pistes sont rangées dans l'ordre d'affichage : la plus haute à l'écran passe
/// au-dessus (knowledge/03). Une piste masquée (`muted`) ou un clip désactivé ne sont pas rendus.
/// Sans transition en cours, un clip donne un calque ; pendant une, deux.
pub fn video_layers_at(sequence: &Sequence, time: Flicks) -> Vec<VideoLayer> {
    let mut layers: Vec<VideoLayer> = Vec::new();
    // Pistes parcourues de haut en bas (ordre d'affichage), dessinées de bas en haut : on
    // empile chaque piste à l'envers, puis on retourne tout à la fin.
    for track in sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.muted)
    {
        match moment_at(track, time) {
            Some(TrackMoment::Clip(clip)) => layers.extend(layer_for(sequence, clip, time)),
            Some(TrackMoment::Transition {
                transition,
                from,
                to,
                progress,
            }) => {
                let eased = ease(transition.easing, progress);
                let size = (sequence.width as f32, sequence.height as f32);
                // Un nul (0.5) n'a pas de calque : seul l'autre côté de la transition est dessiné.
                match (
                    layer_for(sequence, from, time),
                    layer_for(sequence, to, time),
                ) {
                    (Some(mut outgoing), Some(mut incoming)) => {
                        apply_transition(transition, eased, size, &mut outgoing, &mut incoming);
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
    layers
}

/// Le calque d'un clip à `time` (éventuellement hors du clip, dans les poignées d'une
/// transition : les valeurs aux bords sont prolongées).
/// `None` pour un objet nul (0.5) : il n'est jamais dessiné.
fn layer_for(sequence: &Sequence, clip: &Clip, time: Flicks) -> Option<VideoLayer> {
    let local = time - clip.timeline_start;
    let content = match &clip.source {
        ClipSource::Null => return None,
        ClipSource::Media { id } => LayerContent::Media {
            media: id.clone(),
            // Vitesse constante (V4).
            source_time: clip.source_time_at(local),
        },
        ClipSource::Text(text) => LayerContent::Text {
            reveal: text.reveal.value_at(local).clamp(0.0, 1.0),
            animators: active_animators(&text.animators, local),
            path: text.path.as_ref().map(|p| evaluate_path(p, local)),
            text: text.as_ref().clone(),
        },
    };
    let opacity = clip.props.opacity.value_at(local).clamp(0.0, 1.0) * clip.fade_factor(local);
    let t = &clip.props.transform;
    // Pile d'effets (0.5) : les tremblements s'ajoutent au transform du clip, le reste se dessine.
    let (motion, effects) = evaluate_stack(&clip.props.effects, local, sequence.fps);
    let position = t.position.value_at(local);
    Some(VideoLayer {
        parent: chain_at(sequence, clip, time),
        clip: clip.id.clone(),
        content,
        opacity,
        position: Vec2 {
            x: position.x + motion.dx,
            y: position.y + motion.dy,
        },
        scale: t.scale.value_at(local) * motion.scale,
        scale_xy: t.scale_xy.value_at(local),
        rotation: t.rotation.value_at(local) + motion.rotation,
        anchor: t.anchor,
        crop: clip.props.crop,
        tint: [0.0; 4],
        blur: 0.0,
        effects,
    })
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
    /// Le média affiché, `None` pour un texte ou une forme.
    pub fn media(&self) -> Option<&MediaId> {
        match &self.content {
            LayerContent::Media { media, .. } => Some(media),
            _ => None,
        }
    }
}
