//! Mixeur audio de la séquence : un thread qui produit, bloc par bloc, le son de la timeline
//! et le pousse dans la file de la carte son. La carte joue ce son au rythme réel : son
//! compteur d'échantillons joués est l'horloge maître de la lecture (knowledge/03).
//!
//! Le mixeur tourne aussi à l'arrêt : il remplit la file d'avance (la carte, en pause, ne la
//! consomme pas), si bien qu'au moment de lancer la lecture le son est déjà prêt. Quand le projet change,
//! le son en attente est remixé au-delà d'un coussin de 50 ms (`SequenceMix::replace_timeline`) : une
//! modification s'entend en ~75 ms, pas après la file entière.

use crate::timeline::Timeline;
use editor_audio::AudioOutput;
use editor_audio::fx::{Denoiser, DuckSettings, Ducker, VoiceDetector, apply_track_gain};
use editor_audio::mix::{add_with_envelope, clamp_to_unit, crossfade_into, span_in_block};
use editor_core::Flicks;
use editor_core::ids::ClipId;
use editor_core::ids::TrackId;
use editor_core::model::{Clip, Sequence, Track, TrackKind, TrackRole};
use editor_core::playback::audio_clips_in_range;
use editor_core::playback::db_to_gain;
use editor_core::speed::Speed;
use editor_core::time::{FLICKS_PER_SECOND, Rational};
use editor_media::{AudioDecoder, Tempo};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Taille d'un bloc de mixage, en frames audio (~21 ms à 48 kHz).
pub const BLOCK_FRAMES: usize = 1024;

/// Pré-ouverture des décodeurs audio, comme pour la vidéo.
const PREOPEN: Flicks = Flicks(2 * FLICKS_PER_SECOND);

pub enum MixMessage {
    Timeline(Arc<Timeline>),
    /// Repartir de cet instant : la file de la carte est vidée.
    Seek(Flicks),
    /// La sortie audio a été rouverte sur le périphérique par défaut.
    Output(Arc<AudioOutput>),
    /// Avant / après (US-7.2) : `true` = écouter sans le nettoyage de la voix, tant que c'est
    /// maintenu. Lecture seulement : le projet ne change pas, l'export ne le voit jamais.
    BypassCleanVoice(bool),
    Shutdown,
}

/// Gain évalué toutes les 32 frames (0,7 ms à 48 kHz) : assez fin pour un micro-fondu.
const GAIN_STEP: usize = 32;

/// Lit le son d'un clip à partir d'un instant du clip (temps de timeline relatif à son
/// début), vitesse comprise (V4).
struct ClipReader {
    clip: Clip,
    path: PathBuf,
    source: SourceReader,
    /// Courbe de vitesse (E1) : instant du clip jusqu'où le média a été envoyé à `tempo`. Le média
    /// de chaque pas est calculé depuis le début du clip (`offset`) : aucune dérive sur une
    /// longue rampe.
    fed_local: Flicks,
    /// Changement de vitesse sans changer la hauteur (`atempo`), si le clip n'est pas à 1×.
    tempo: Option<Tempo>,
    /// Son prêt à mixer (après `tempo`), entrelacé.
    ready: VecDeque<f32>,
    /// Instant du clip correspondant au prochain échantillon rendu.
    next_local: Flicks,
    /// Nettoyage de la voix du clip (réduction de bruit), avec sa mémoire (trames RNNoise).
    denoiser: Option<Denoiser>,
    /// Son brut retardé comme la sortie de RNNoise (avec `denoiser` seulement) : l'avant / après
    /// le rend à la place du son nettoyé, calé pareil, sans rouvrir ni déplacer le décodeur.
    dry: VecDeque<f32>,
}

/// Le média lu dans le sens du clip : vers l'avant, ou en reculant (lecture inverse, E1).
enum SourceReader {
    Forward(ForwardReader),
    Backward(BackwardReader),
}

/// Lecture inverse (E1) : morceaux de `REVERSE_CHUNK` décodés vers l'avant puis retournés.
struct BackwardReader {
    decoder: AudioDecoder,
    /// Échantillons déjà retournés, prêts (entrelacés).
    buffer: VecDeque<f32>,
    /// Instant du média où s'arrête ce qui reste à lire (on lit vers 0).
    cursor: Flicks,
}

/// Taille d'un morceau de son lu à l'envers.
const REVERSE_CHUNK: Flicks = Flicks(FLICKS_PER_SECOND / 2);

/// Lecture normale, à partir d'un instant du média.
struct ForwardReader {
    decoder: AudioDecoder,
    /// Échantillons décodés pas encore mixés (entrelacés).
    buffer: VecDeque<f32>,
    /// Instant du média correspondant au premier échantillon de `buffer`.
    next_time: Flicks,
    /// Plus rien à décoder : on complète avec du silence.
    finished: bool,
    aligned: bool,
}

/// Le son de la séquence, bloc par bloc, à partir d'un instant. Sans carte son : utilisé par
/// la lecture (`Mixer`, temps réel) et par l'export (hors temps réel, même résultat).
///
/// Ducking (2026-11-25) : les pistes réglées pour baisser sous la voix sont baissées en direct,
/// d'après le son des pistes de rôle Voix. Le mixage interne tourne `LOOKAHEAD` en avance sur le
/// son rendu (chaque bus passe par une ligne à retard) : la musique commence à baisser juste
/// AVANT le premier mot. Après un seek, un préroulé rejoue le passé proche (maintien, attaque,
/// relâchement) pour que le gain soit celui qu'aurait donné une lecture depuis le début.
pub struct SequenceMix {
    timeline: Option<Arc<Timeline>>,
    readers: HashMap<ClipId, ClipReader>,
    rate: u32,
    channels: usize,
    /// Instant de la timeline du prochain bloc à produire.
    origin: Flicks,
    /// Frames produites depuis `origin` (compteur entier : pas de dérive d'arrondi).
    produced: i64,
    /// Gain appliqué à tout le mixage (normalisation de loudness de l'export), linéaire.
    master_gain: f32,
    /// Son rendu pas encore rendu par `next_block` (entrelacé).
    ready: VecDeque<f32>,
    /// Frames mixées en interne depuis le seek (préroulé compris).
    rendered: i64,
    /// Préroulé choisi au premier bloc après le seek (frames) : `None` = pas encore choisi.
    preroll: Option<i64>,
    /// Ligne à retard de `LOOKAHEAD` par piste (son de la piste après volume et balance).
    delays: HashMap<TrackId, VecDeque<f32>>,
    detector: VoiceDetector,
    duckers: HashMap<TrackId, Ducker>,
    /// Ancien son retiré de la file par `replace_timeline`, fondu dans le prochain bloc.
    fade_from: Vec<f32>,
    /// Avant / après du nettoyage de la voix (US-7.2) : les clips nettoyés rendent leur son brut.
    /// Posé par la lecture seulement (`set_clean_voice_bypass`) ; l'export ne l'appelle jamais.
    bypass_clean_voice: bool,
}

/// Avance de la détection de la voix sur le son rendu (50 ms) : avec l'attaque par défaut
/// (50 ms), la musique est déjà baissée quand le premier mot commence.
const LOOKAHEAD: Flicks = Flicks(FLICKS_PER_SECOND / 20);

/// Une piste pendant le rendu d'un bloc : sa ligne à retard et son ducking, s'il est réglé.
struct Lane {
    track: TrackId,
    delay: VecDeque<f32>,
    duck: Option<(Ducker, DuckSettings)>,
}

/// La piste baisse sous la voix : ducking activé, et ce n'est pas elle-même une voix.
fn is_ducked(track: &Track) -> bool {
    track.ducking.enabled && track.role != TrackRole::Voice
}

impl SequenceMix {
    pub fn new(rate: u32, channels: u16) -> SequenceMix {
        SequenceMix {
            timeline: None,
            readers: HashMap::new(),
            rate,
            channels: usize::from(channels),
            origin: Flicks::ZERO,
            produced: 0,
            master_gain: 1.0,
            ready: VecDeque::new(),
            rendered: 0,
            preroll: None,
            delays: HashMap::new(),
            detector: VoiceDetector::new(rate),
            duckers: HashMap::new(),
            fade_from: Vec::new(),
            bypass_clean_voice: false,
        }
    }

    pub fn set_timeline(&mut self, timeline: Arc<Timeline>) {
        self.timeline = Some(timeline);
    }

    pub fn has_timeline(&self) -> bool {
        self.timeline.is_some()
    }

    /// Nouvelle timeline PENDANT que le son part vers la carte (lecture, ou file remplie à l'arrêt) :
    /// le son déjà mixé avec l'ancienne n'est gardé que sur `cushion` frames (le temps de remixer
    /// sans priver la carte). `truncate(cushion)` retire le reste de la file et le renvoie ; le mixage
    /// repart de l'instant de la première frame retirée, avec un fondu enchaîné de `crossfade`
    /// frames depuis l'ancien son. L'horloge (frames jouées) ne bouge pas.
    pub fn replace_timeline(
        &mut self,
        timeline: Arc<Timeline>,
        cushion: usize,
        crossfade: usize,
        truncate: impl FnOnce(usize) -> Vec<f32>,
    ) {
        let replaced = self.timeline.is_some();
        self.timeline = Some(timeline);
        if replaced {
            self.remix_queued(cushion, crossfade, truncate);
        }
    }

    /// Avant / après du nettoyage de la voix (US-7.2), PENDANT la lecture : le son en attente est
    /// remixé au-delà de `cushion`, comme après une modification (`replace_timeline`) : décodeurs
    /// gardés et déplacés, file pas plus longue, fondu de `crossfade` frames au raccord.
    pub fn set_clean_voice_bypass(
        &mut self,
        bypass: bool,
        cushion: usize,
        crossfade: usize,
        truncate: impl FnOnce(usize) -> Vec<f32>,
    ) {
        if self.bypass_clean_voice == bypass {
            return;
        }
        self.bypass_clean_voice = bypass;
        if self.timeline.is_some() {
            self.remix_queued(cushion, crossfade, truncate);
        }
    }

    pub fn clean_voice_bypassed(&self) -> bool {
        self.bypass_clean_voice
    }

    /// Garde `cushion` frames de la file, remixe la suite depuis l'instant de la première frame
    /// retirée, avec un fondu enchaîné de `crossfade` frames depuis l'ancien son.
    fn remix_queued(
        &mut self,
        cushion: usize,
        crossfade: usize,
        truncate: impl FnOnce(usize) -> Vec<f32>,
    ) {
        let dropped = truncate(cushion);
        let frames = dropped.len() / self.channels.max(1);
        if frames == 0 {
            return;
        }
        let time = self.origin + Flicks::from_samples(self.produced - frames as i64, self.rate);
        self.seek(time);
        let fade = crossfade.min(frames) * self.channels;
        self.fade_from = dropped;
        self.fade_from.truncate(fade);
    }

    /// Repart de `time` : les lecteurs de clips seront déplacés au bon endroit (`reader_for`, décodeurs gardés).
    pub fn seek(&mut self, time: Flicks) {
        self.origin = time;
        self.produced = 0;
        self.ready.clear();
        self.rendered = 0;
        self.preroll = None;
        self.delays.clear();
        self.detector = VoiceDetector::new(self.rate);
        self.duckers.clear();
        self.fade_from.clear();
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        self.master_gain = gain;
    }

    /// Instant de la timeline du prochain bloc.
    pub fn position(&self) -> Flicks {
        self.origin + Flicks::from_samples(self.produced, self.rate)
    }

    fn frames_of(&self, duration: Flicks) -> i64 {
        frames_at(duration, self.rate) as i64
    }

    /// Produit le bloc suivant (`BLOCK_FRAMES` frames, silence là où aucun clip n'est audible).
    pub fn next_block(&mut self) -> Vec<f32> {
        let wanted = BLOCK_FRAMES * self.channels;
        let Some(timeline) = self.timeline.clone() else {
            // Pas encore de timeline : du silence, et le mixage repartira de l'instant suivant.
            let next = self.position() + Flicks::from_samples(BLOCK_FRAMES as i64, self.rate);
            self.seek(next);
            return vec![0.0f32; wanted];
        };
        while self.ready.len() < wanted {
            self.render_step(&timeline);
        }
        self.produced += BLOCK_FRAMES as i64;
        let mut block: Vec<f32> = self.ready.drain(..wanted).collect();
        if !self.fade_from.is_empty() {
            crossfade_into(&mut block, &self.fade_from, self.channels);
            self.fade_from.clear();
        }
        block
    }

    /// Préroulé après un seek, en frames : de quoi retrouver l'état du ducking (maintien, attaque,
    /// relâchement des pistes baissées) ; rien sans piste baissée.
    fn preroll_frames(&self, sequence: &Sequence) -> i64 {
        let longest = sequence
            .tracks
            .iter()
            .filter(|t| is_ducked(t))
            .map(|t| t.ducking.attack + t.ducking.release)
            .max();
        match longest {
            Some(ramps) => self.frames_of(ramps) + self.detector.hold_frames() as i64,
            None => 0,
        }
    }

    /// Mixe un bloc interne (`LOOKAHEAD` en avance sur le son rendu) et pousse dans `ready` le
    /// son rendu correspondant, ducking appliqué (moins ce qui tombe avant `origin`).
    fn render_step(&mut self, timeline: &Timeline) {
        let rate = self.rate;
        let channels = self.channels;
        let sequence = &timeline.sequence;
        let preroll = match self.preroll {
            Some(frames) => frames,
            None => *self.preroll.insert(self.preroll_frames(sequence)),
        };
        let lookahead = self.frames_of(LOOKAHEAD);
        let first = self.rendered;
        // Le mixage interne part de `origin - preroll` ; le son rendu le suit avec `lookahead` de
        // retard (lignes à retard), la détection de la voix voit donc `lookahead` plus loin.
        let start = self.origin + Flicks::from_samples(first - preroll, rate);
        self.rendered += BLOCK_FRAMES as i64;
        let buses = self.mix_buses(timeline, start);

        // Bus des voix (détection), puis une ligne à retard et un ducking (s'il est réglé) par
        // piste, rangés dans l'ordre des bus pour la boucle par frame.
        let mut voice = vec![0.0f32; BLOCK_FRAMES * channels];
        let silence = lookahead.max(0) as usize * channels;
        let mut lanes: Vec<Lane> = Vec::with_capacity(buses.len());
        for (track, bus) in &buses {
            if track.role == TrackRole::Voice {
                for (v, s) in voice.iter_mut().zip(bus) {
                    *v += s;
                }
            }
            // Une piste nouvelle part du silence pour la durée de l'avance.
            let mut delay = self
                .delays
                .remove(&track.id)
                .unwrap_or_else(|| std::iter::repeat_n(0.0, silence).collect());
            delay.extend(bus);
            let duck = is_ducked(track).then(|| {
                let settings = DuckSettings {
                    amount_db: track.ducking.amount_db,
                    attack_frames: self.frames_of(track.ducking.attack).max(0) as usize,
                    release_frames: self.frames_of(track.ducking.release).max(0) as usize,
                };
                let ducker = self.duckers.remove(&track.id).unwrap_or_default();
                (ducker, settings)
            });
            lanes.push(Lane {
                track: track.id.clone(),
                delay,
                duck,
            });
        }

        let mut frame = vec![0.0f32; channels];
        for (i, voice_frame) in voice.chunks_exact(channels).enumerate() {
            let speaking = self.detector.push(voice_frame);
            frame.fill(0.0);
            for lane in &mut lanes {
                let gain = match lane.duck.as_mut() {
                    Some((ducker, settings)) => ducker.next(speaking, settings),
                    None => 1.0,
                };
                for out in frame.iter_mut() {
                    *out += lane.delay.pop_front().unwrap_or(0.0) * gain;
                }
            }
            // Son rendu de l'instant `origin - preroll - lookahead + (first + i)` : rien avant `origin`.
            if first + i as i64 >= preroll + lookahead {
                clamp_to_unit(&mut frame);
                self.ready.extend(&frame);
            }
        }
        // Les pistes retirées perdent leur ligne et leur ducking.
        self.delays.clear();
        self.duckers.clear();
        for lane in lanes {
            if let Some((ducker, _)) = lane.duck {
                self.duckers.insert(lane.track.clone(), ducker);
            }
            self.delays.insert(lane.track, lane.delay);
        }
    }

    /// Le son de chaque piste audio sur le bloc qui commence à `start`, volume et balance de piste
    /// appliqués (un bus par piste, dans l'ordre des pistes).
    fn mix_buses(&mut self, timeline: &Timeline, start: Flicks) -> Vec<(Track, Vec<f32>)> {
        let _span = tracing::trace_span!("mix.block").entered();
        let rate = self.rate;
        let channels = self.channels;
        let block_duration = Flicks::from_samples(BLOCK_FRAMES as i64, rate);
        let sequence = &timeline.sequence;
        let audible = audio_clips_in_range(sequence, start, start + block_duration + PREOPEN);
        // Ferme les décodeurs des clips qui ne sont plus audibles ou plus à venir.
        self.readers
            .retain(|id, _| audible.iter().any(|p| &p.clip.id == id));

        let mut buses: Vec<(Track, Vec<f32>)> = sequence
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .map(|t| (t.clone(), vec![0.0f32; BLOCK_FRAMES * channels]))
            .collect();
        let micro_fades = sequence.micro_fades;
        for played in &audible {
            let clip = &played.clip;
            let Some(source) = clip.media().and_then(|m| timeline.source(m)) else {
                continue;
            };
            // Plage de lecture : le clip, plus les poignées de ses fondus enchaînés (V4).
            match span_in_block(start, BLOCK_FRAMES, rate, played.start, played.end) {
                Some((from, to)) => {
                    let block_time = start + Flicks::from_samples(from as i64, rate);
                    let local = block_time - clip.timeline_start;
                    let master = self.master_gain;
                    let bypass = self.bypass_clean_voice;
                    let Some(reader) = self.reader_for(clip, &source.path, local, rate, channels)
                    else {
                        continue;
                    };
                    let samples = reader.read_with_fx(to - from, channels, rate, bypass);
                    let Some((_, bus)) = buses.iter_mut().find(|(t, _)| t.id == played.track)
                    else {
                        continue;
                    };
                    // Volume, fondus, fondu enchaîné et micro-fondus, évalués finement.
                    let gain_at = |i: usize| {
                        let t = start + Flicks::from_samples((from + i) as i64, rate);
                        played.gain_at(t, micro_fades) * master
                    };
                    add_with_envelope(bus, from, &samples, channels, GAIN_STEP, gain_at);
                }
                None => {
                    // Le clip commence bientôt : on ouvre son décodeur à l'avance.
                    let local = played.start - clip.timeline_start;
                    let _ = self.reader_for(clip, &source.path, local, rate, channels);
                }
            }
        }
        for (track, bus) in &mut buses {
            apply_track_gain(bus, channels, db_to_gain(track.volume_db), track.pan);
        }
        buses
    }

    /// Le lecteur du clip, positionné à l'instant `local` du clip. (Ré)ouvert si le clip a
    /// changé ou si la lecture n'est plus contiguë (seek, modification du projet).
    fn reader_for(
        &mut self,
        clip: &Clip,
        path: &std::path::Path,
        local: Flicks,
        rate: u32,
        channels: usize,
    ) -> Option<&mut ClipReader> {
        // Tolérance d'un échantillon : en deçà, c'est la suite naturelle de la lecture.
        let tolerance = Flicks::from_samples(1, rate);
        let reusable = self.readers.get(&clip.id).is_some_and(|r| {
            r.clip == *clip && r.path == path && (r.next_local - local).0.abs() <= tolerance.0
        });
        if !reusable {
            // Même fichier (clip modifié, remix après une modification, seek) : on garde son
            // décodeur et on le déplace. Rouvrir le fichier coûte ~30 ms (FFmpeg analyse le flux),
            // de quoi priver la carte de son après chaque modification ; un seek ne coûte presque rien.
            let decoder = self
                .readers
                .remove(&clip.id)
                .filter(|r| r.path == path && r.clip.audio_stream == clip.audio_stream)
                .map(|r| r.source.into_decoder());
            match ClipReader::open(decoder, clip, path, local, rate, channels) {
                Ok(reader) => {
                    self.readers.insert(clip.id.clone(), reader);
                }
                Err(e) => {
                    tracing::warn!(error = %e, clip = %clip.id.0, "son du clip illisible");
                    return None;
                }
            }
        }
        self.readers.get_mut(&clip.id)
    }
}

/// Le mixeur temps réel de la lecture : pousse le son de la séquence vers la carte son.
pub struct Mixer {
    output: Arc<AudioOutput>,
    mix: SequenceMix,
}

impl Mixer {
    pub fn new(output: Arc<AudioOutput>) -> Mixer {
        let mix = SequenceMix::new(output.sample_rate(), output.channels());
        Mixer { output, mix }
    }

    pub fn run(mut self, rx: Receiver<MixMessage>) {
        loop {
            // Recalculé à chaque tour : une sortie rouverte peut avoir une autre fréquence.
            let rate = self.output.sample_rate();
            let ahead = frames_at(AHEAD, rate);
            let full = !self.mix.has_timeline() || self.output.queued_frames() > ahead;
            // Quand il n'y a rien à faire, on attend un message (ou 5 ms) au lieu de tourner.
            let message = if full {
                match rx.recv_timeout(Duration::from_millis(5)) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                rx.try_recv().ok()
            };
            if let Some(message) = message {
                match message {
                    // Projet modifié : le son en attente est remixé tout de suite (au-delà d'un petit
                    // coussin), sans attendre que l'ancien soit joué.
                    MixMessage::Timeline(timeline) => {
                        let output = Arc::clone(&self.output);
                        self.mix.replace_timeline(
                            timeline,
                            frames_at(EDIT_CUSHION, rate),
                            frames_at(EDIT_CROSSFADE, rate),
                            |keep| output.truncate_queue(keep),
                        );
                    }
                    // Sortie rouverte (périphérique changé) : autre format possible, donc nouveau mixage ;
                    // le lecteur renvoie ensuite la timeline et la position.
                    MixMessage::Output(output) => {
                        let bypass = self.mix.clean_voice_bypassed();
                        self.mix = SequenceMix::new(output.sample_rate(), output.channels());
                        self.mix
                            .set_clean_voice_bypass(bypass, 0, 0, |_| Vec::new());
                        self.output = output;
                    }
                    MixMessage::BypassCleanVoice(bypass) => {
                        let output = Arc::clone(&self.output);
                        self.mix.set_clean_voice_bypass(
                            bypass,
                            frames_at(EDIT_CUSHION, rate),
                            frames_at(EDIT_CROSSFADE, rate),
                            |keep| output.truncate_queue(keep),
                        );
                    }
                    MixMessage::Seek(time) => {
                        self.mix.seek(time);
                        self.output.reset();
                    }
                    MixMessage::Shutdown => return,
                }
                continue; // traiter tous les messages en attente avant de mixer
            }
            if !full {
                let block = self.mix.next_block();
                self.output.push(&block);
            }
        }
    }
}

/// Son mixé d'avance dans la file de la carte (200 ms) : de la marge contre un mixage lent, sans
/// effet sur la latence d'une modification (la file est remixée, voir `EDIT_CUSHION`).
const AHEAD: Flicks = Flicks(FLICKS_PER_SECOND / 5);
/// Ancien son gardé dans la file quand le projet change (50 ms) : de quoi remixer la suite (décodeurs
/// rouverts, préroulé du ducking) sans que la carte manque de son. C'est l'essentiel du délai
/// avant d'entendre une modification, avec la latence de sortie de la carte.
const EDIT_CUSHION: Flicks = Flicks(FLICKS_PER_SECOND / 20);
/// Fondu enchaîné entre l'ancien son et le remix (5 ms) : pas de clic au raccord.
const EDIT_CROSSFADE: Flicks = Flicks(FLICKS_PER_SECOND / 200);

/// Une durée en frames audio à la fréquence `rate`.
fn frames_at(duration: Flicks, rate: u32) -> usize {
    duration
        .to_frame_nearest(Rational::new_unchecked(rate, 1))
        .max(0) as usize
}

impl ClipReader {
    /// Lecteur du clip à l'instant `local`, sur `decoder` (déjà ouvert sur ce fichier) s'il y en
    /// a un, sinon sur un décodeur neuf.
    fn open(
        decoder: Option<AudioDecoder>,
        clip: &Clip,
        path: &std::path::Path,
        local: Flicks,
        rate: u32,
        channels: usize,
    ) -> Result<ClipReader, editor_media::MediaError> {
        let mut decoder = match decoder {
            Some(decoder) => decoder,
            None => AudioDecoder::open(path, clip.audio_stream as usize, rate, channels as u16)?,
        };
        let media_time = clip.source_time_at(local);
        let source = if clip.props.reversed {
            SourceReader::Backward(BackwardReader {
                decoder,
                buffer: VecDeque::new(),
                // `source_time_at` vise l'intérieur de la matière (un flick avant la fin).
                cursor: media_time + Flicks(1),
            })
        } else {
            decoder.seek(media_time)?;
            SourceReader::Forward(ForwardReader {
                decoder,
                buffer: VecDeque::new(),
                next_time: media_time,
                finished: false,
                aligned: false,
            })
        };
        // Vitesse ≠ 1 : `atempo` (la hauteur du son ne change pas). Courbe : la vitesse change
        // en cours de route, assez d'étages pour la plus lente.
        let speed = &clip.props.speed;
        let tempo = match speed {
            Speed::Curve { keyframes, .. } => {
                let slowest = keyframes
                    .iter()
                    .map(|k| f64::from(k.value))
                    .fold(f64::MAX, f64::min);
                Some(Tempo::variable(
                    rate,
                    channels as u16,
                    slowest,
                    speed.rate_at(local),
                )?)
            }
            _ if speed.is_normal() => None,
            _ => Some(Tempo::new(rate, channels as u16, speed.rate())?),
        };
        // Nettoyage de la voix : changer son réglage change le clip, le lecteur est rouvert.
        let denoiser = (clip.props.clean_voice > 0.0).then(|| Denoiser::new(channels));
        let delayed = denoiser.is_some();
        // Le son brut part du même silence que la sortie de RNNoise (une trame).
        let dry = if delayed {
            std::iter::repeat_n(0.0, Denoiser::LATENCY_FRAMES * channels).collect()
        } else {
            VecDeque::new()
        };
        let mut reader = ClipReader {
            clip: clip.clone(),
            path: path.to_owned(),
            source,
            fed_local: local,
            tempo,
            ready: VecDeque::new(),
            next_local: local,
            denoiser,
            dry,
        };
        if delayed {
            // RNNoise rend le son avec une trame de retard : on lit cette trame d'avance (et on
            // jette le silence qui en sort) pour que le son débruité reste calé sur l'image.
            let _ = reader.read_with_fx(Denoiser::LATENCY_FRAMES, channels, rate, false);
            reader.next_local = local;
        }
        Ok(reader)
    }

    /// Comme `read`, puis le nettoyage de la voix du clip s'il est réglé. `bypass` (avant / après,
    /// lecture seulement) rend le son brut, retardé comme le son nettoyé : même calage sur l'image.
    fn read_with_fx(
        &mut self,
        frames: usize,
        channels: usize,
        rate: u32,
        bypass: bool,
    ) -> Vec<f32> {
        let mut samples = self.read(frames, channels, rate);
        if let Some(denoiser) = self.denoiser.as_mut() {
            self.dry.extend(samples.iter().copied());
            let dry: Vec<f32> = self.dry.drain(..samples.len()).collect();
            // RNNoise tourne même contourné : sa mémoire reste celle d'une lecture continue.
            denoiser.process(self.clip.props.clean_voice, &mut samples);
            if bypass {
                return dry;
            }
        }
        samples
    }

    /// Les `frames` frames suivantes du clip (silence au-delà de la fin du média).
    fn read(&mut self, frames: usize, channels: usize, rate: u32) -> Vec<f32> {
        let wanted = frames * channels;
        match self.tempo.as_mut() {
            None => {
                let out = self.source.read(frames, channels, rate);
                self.ready.extend(out);
            }
            Some(tempo) if matches!(self.clip.props.speed, Speed::Curve { .. }) => {
                // Courbe de vitesse : par pas d'un bloc de son rendu, le média que la courbe lit
                // pendant ce pas (compté depuis le début du clip), à la vitesse moyenne du pas.
                let speed = &self.clip.props.speed;
                let step = Flicks::from_samples(BLOCK_FRAMES as i64, rate);
                let sample = |t: Flicks| {
                    i128::from(speed.offset(t).0) * i128::from(rate) / i128::from(FLICKS_PER_SECOND)
                };
                // `atempo` traite le son avec un temps de retard (`latency_frames` de média) : la
                // vitesse donnée est celle de l'instant qu'il traite, pas de celui qu'on lui envoie.
                let latency = Flicks::from_samples(tempo.latency_frames() as i64, rate);
                let mut stalled = 0;
                while self.ready.len() < wanted && stalled < 8 {
                    let (from, to) = (self.fed_local, self.fed_local + step);
                    let count = (sample(to) - sample(from)).max(0) as usize;
                    let processed = speed.local_for_offset(speed.offset(from) - latency);
                    let media = sample(processed + step) - sample(processed);
                    let tempo_rate = media.max(1) as f64 / BLOCK_FRAMES as f64;
                    if let Err(e) = tempo.set_rate(tempo_rate.clamp(0.05, 100.0)) {
                        tracing::warn!(error = %e, "vitesse du son non appliquée");
                    }
                    let input = self.source.read(count, channels, rate);
                    self.fed_local = to;
                    let before = self.ready.len();
                    let mut out = Vec::new();
                    let pushed = tempo.push(&input).and_then(|()| tempo.pull(&mut out));
                    if let Err(e) = pushed {
                        tracing::warn!(error = %e, "atempo en erreur, silence");
                        break;
                    }
                    self.ready.extend(out);
                    stalled = if self.ready.len() == before {
                        stalled + 1
                    } else {
                        0
                    };
                }
            }
            Some(tempo) => {
                // Morceaux de média passés dans `atempo` jusqu'à avoir assez de son.
                let mut stalled = 0;
                while self.ready.len() < wanted && stalled < 8 {
                    let input = self.source.read(BLOCK_FRAMES, channels, rate);
                    let before = self.ready.len();
                    let mut out = Vec::new();
                    let pushed = tempo.push(&input).and_then(|()| tempo.pull(&mut out));
                    if let Err(e) = pushed {
                        tracing::warn!(error = %e, "atempo en erreur, silence");
                        break;
                    }
                    self.ready.extend(out);
                    stalled = if self.ready.len() == before {
                        stalled + 1
                    } else {
                        0
                    };
                }
            }
        }
        let available = wanted.min(self.ready.len());
        let mut out: Vec<f32> = self.ready.drain(..available).collect();
        out.resize(wanted, 0.0);
        self.next_local = self.next_local + Flicks::from_samples(frames as i64, rate);
        out
    }
}

impl ForwardReader {
    /// Les `frames` frames suivantes (silence au-delà de la fin du fichier).
    fn read(&mut self, frames: usize, channels: usize, rate: u32) -> Vec<f32> {
        let wanted = frames * channels;
        while self.buffer.len() < wanted && !self.finished {
            match self.decoder.next_chunk() {
                Ok(Some(chunk)) => {
                    let samples = if self.aligned {
                        chunk.samples
                    } else {
                        // Après un seek, le décodage reprend un peu (ou beaucoup) avant
                        // l'instant visé : les blocs qui finissent avant sont jetés, celui qui
                        // le contient est coupé. (Bug trouvé au M4 : seul le premier bloc
                        // était coupé, le son pouvait garder jusqu'à plusieurs secondes d'avance.)
                        let frames = (chunk.samples.len() / channels.max(1)) as i64;
                        let chunk_end = chunk.pts + Flicks::from_samples(frames, rate);
                        if chunk_end <= self.next_time {
                            continue;
                        }
                        self.aligned = true;
                        align_to(chunk.samples, chunk.pts, self.next_time, rate, channels)
                    };
                    self.buffer.extend(samples);
                }
                Ok(None) => self.finished = true,
                Err(e) => {
                    tracing::warn!(error = %e, "erreur de décodage audio, fin du clip");
                    self.finished = true;
                }
            }
        }
        let available = wanted.min(self.buffer.len());
        let mut out: Vec<f32> = self.buffer.drain(..available).collect();
        out.resize(wanted, 0.0);
        self.next_time = self.next_time + Flicks::from_samples(frames as i64, rate);
        out
    }
}

impl SourceReader {
    fn read(&mut self, frames: usize, channels: usize, rate: u32) -> Vec<f32> {
        match self {
            SourceReader::Forward(reader) => reader.read(frames, channels, rate),
            SourceReader::Backward(reader) => reader.read(frames, channels, rate),
        }
    }

    /// Le décodeur, gardé pour le prochain lecteur du même fichier.
    fn into_decoder(self) -> AudioDecoder {
        match self {
            SourceReader::Forward(reader) => reader.decoder,
            SourceReader::Backward(reader) => reader.decoder,
        }
    }
}

impl BackwardReader {
    /// Les `frames` frames suivantes en reculant dans le média (silence avant son début).
    fn read(&mut self, frames: usize, channels: usize, rate: u32) -> Vec<f32> {
        let channels = channels.max(1);
        let wanted = frames * channels;
        while self.buffer.len() < wanted && self.cursor > Flicks::ZERO {
            let from = (self.cursor - REVERSE_CHUNK).max(Flicks::ZERO);
            let chunk = self.decode_range(from, self.cursor, channels, rate);
            // Le morceau est retourné frame par frame (les canaux gardent leur ordre).
            for frame in chunk.chunks_exact(channels).rev() {
                self.buffer.extend(frame.iter().copied());
            }
            self.cursor = from;
        }
        let available = wanted.min(self.buffer.len());
        let mut out: Vec<f32> = self.buffer.drain(..available).collect();
        out.resize(wanted, 0.0);
        out
    }

    /// Le son du média entre `from` et `to`, dans l'ordre normal.
    fn decode_range(&mut self, from: Flicks, to: Flicks, channels: usize, rate: u32) -> Vec<f32> {
        let frames = |d: Flicks| {
            (i128::from(d.0) * i128::from(rate) / i128::from(FLICKS_PER_SECOND)) as usize
        };
        let wanted = frames(to - from) * channels;
        if let Err(e) = self.decoder.seek(from) {
            tracing::warn!(error = %e, "seek audio impossible (lecture inverse)");
            return vec![0.0; wanted];
        }
        let mut out: Vec<f32> = Vec::with_capacity(wanted);
        let mut aligned = false;
        while out.len() < wanted {
            match self.decoder.next_chunk() {
                Ok(Some(chunk)) => {
                    if aligned {
                        out.extend(chunk.samples);
                        continue;
                    }
                    let n = (chunk.samples.len() / channels) as i64;
                    if chunk.pts + Flicks::from_samples(n, rate) <= from {
                        continue;
                    }
                    aligned = true;
                    out.extend(align_to(chunk.samples, chunk.pts, from, rate, channels));
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::warn!(error = %e, "erreur de décodage audio (lecture inverse)");
                    break;
                }
            }
        }
        out.resize(wanted, 0.0);
        out
    }
}

/// Aligne un bloc décodé qui commence à `pts` pour qu'il commence à `target` : silence
/// ajouté s'il commence après, échantillons retirés s'il commence avant.
pub fn align_to(
    samples: Vec<f32>,
    pts: Flicks,
    target: Flicks,
    rate: u32,
    channels: usize,
) -> Vec<f32> {
    let frames =
        |d: Flicks| (d.0 as i128 * i128::from(rate) / i128::from(FLICKS_PER_SECOND)) as usize;
    if pts > target {
        let mut padded = vec![0.0; frames(pts - target) * channels];
        padded.extend(samples);
        padded
    } else {
        let skip = (frames(target - pts) * channels).min(samples.len());
        samples[skip..].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_starting_after_the_target_is_padded_with_silence() {
        let aligned = align_to(
            vec![1.0; 4],
            Flicks::from_samples(2, 48_000),
            Flicks::ZERO,
            48_000,
            2,
        );
        assert_eq!(aligned, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn audio_starting_before_the_target_is_trimmed() {
        let samples = vec![1.0, 1.0, 2.0, 2.0, 3.0, 3.0];
        let aligned = align_to(
            samples,
            Flicks::ZERO,
            Flicks::from_samples(1, 48_000),
            48_000,
            2,
        );
        assert_eq!(aligned, vec![2.0, 2.0, 3.0, 3.0]);
    }
}

/// Critères V4 du mixeur, sur de vrais fichiers WAV écrits pour l'occasion (décodés par
/// FFmpeg comme n'importe quel média) : fondu en puissance constante, coupe sans clic,
/// vitesse avec synchro et hauteur conservées, lecture inverse.
#[cfg(test)]
mod v4_tests {
    use super::*;
    use editor_core::Editor;
    use editor_core::command::*;
    use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
    use editor_core::model::{Easing, Keyframe, Project};
    use editor_core::speed::SpeedSound;
    use editor_core::{Command, Origin, Transaction};
    use std::collections::HashMap;
    use std::path::Path;

    const RATE: u32 = 48_000;

    /// Écrit un WAV 16 bits stéréo. `sample(i)` : valeur (−1 à 1) de la frame `i`.
    fn write_wav(path: &Path, seconds: f64, sample: impl Fn(usize) -> f64) {
        let frames = (seconds * f64::from(RATE)) as usize;
        let data_len = (frames * 4) as u32;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);
        bytes.extend(b"RIFF");
        bytes.extend((36 + data_len).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); // PCM
        bytes.extend(2u16.to_le_bytes()); // stéréo
        bytes.extend(RATE.to_le_bytes());
        bytes.extend((RATE * 4).to_le_bytes());
        bytes.extend(4u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data_len.to_le_bytes());
        for i in 0..frames {
            let v = (sample(i).clamp(-1.0, 1.0) * 32767.0) as i16;
            bytes.extend(v.to_le_bytes());
            bytes.extend(v.to_le_bytes());
        }
        std::fs::write(path, bytes).expect("écriture du WAV");
    }

    fn temp_wav(name: &str, seconds: f64, sample: impl Fn(usize) -> f64) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-v4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        let path = dir.join(name);
        write_wav(&path, seconds, sample);
        path
    }

    fn sine(freq: f64) -> impl Fn(usize) -> f64 {
        move |i| 0.5 * (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(RATE)).sin()
    }

    /// Projet avec les fichiers importés ; `commands` posent les clips (une transaction
    /// chacune).
    fn timeline(files: &[(&str, &Path)], commands: Vec<Command>) -> Arc<Timeline> {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let mut setup = Vec::new();
        for (id, path) in files {
            setup.push(Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId::new(*id),
                    path: path.display().to_string(),
                    fingerprint: format!("fp-{id}"),
                }],
            }));
            setup.push(Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(*id),
                info: editor_media::probe(path).expect("probe").to_media_info(),
            }));
        }
        let tx = |commands| Transaction {
            label: "test".into(),
            origin: Origin::User,
            commands,
        };
        editor.dispatch(&tx(setup)).expect("import");
        for command in commands {
            editor.dispatch(&tx(vec![command])).expect("montage");
        }
        Arc::new(Timeline::from_project(editor.project(), &HashMap::new()).expect("timeline"))
    }

    fn audio_clip(
        id: &str,
        media: &str,
        at: Flicks,
        source_in: Flicks,
        duration: Flicks,
    ) -> Command {
        Command::AddClip(AddClip {
            id: ClipId::new(id),
            media: MediaId::new(media),
            track: TrackId::new("s.a1"),
            at,
            source_in: Some(source_in),
            duration: Some(duration),
            mode: None,
        })
    }

    /// Le mixage de la séquence de 0 à `seconds`, canal gauche seulement.
    fn render(timeline: Arc<Timeline>, seconds: f64) -> Vec<f32> {
        let mut mix = SequenceMix::new(RATE, 2);
        mix.set_timeline(timeline);
        mix.seek(Flicks::ZERO);
        let frames = (seconds * f64::from(RATE)) as usize;
        let mut left = Vec::with_capacity(frames + BLOCK_FRAMES);
        while left.len() < frames {
            left.extend(mix.next_block().as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        left.truncate(frames);
        left
    }

    fn at(seconds: f64) -> usize {
        (seconds * f64::from(RATE)) as usize
    }

    fn rms(samples: &[f32]) -> f64 {
        let sum: f64 = samples.iter().map(|v| f64::from(*v).powi(2)).sum();
        (sum / samples.len().max(1) as f64).sqrt()
    }

    /// Fréquence par comptage des passages à zéro montants.
    fn frequency(samples: &[f32]) -> f64 {
        let crossings = samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        crossings as f64 * f64::from(RATE) / samples.len().max(1) as f64
    }

    #[test]
    fn a_one_second_constant_power_fade_out_is_minus_3_db_at_its_middle() {
        let wav = temp_wav("fade.wav", 4.0, sine(440.0));
        let timeline = timeline(
            &[("m", &wav)],
            vec![
                audio_clip(
                    "c",
                    "m",
                    Flicks::ZERO,
                    Flicks::ZERO,
                    Flicks::from_seconds(4),
                ),
                Command::SetClipFade(SetClipFade {
                    clips: vec![ClipId::new("c")],
                    fade_in: None,
                    fade_out: Some(FadeChange {
                        duration: Flicks::from_seconds(1),
                        curve: None,
                    }),
                }),
            ],
        );
        let left = render(timeline, 4.0);
        // Fenêtre de 10 ms (4,4 périodes de 440 Hz) au milieu du fondu, comparée au plein son.
        let full = rms(&left[at(1.0)..at(1.0) + 480]);
        let middle = rms(&left[at(3.5) - 240..at(3.5) + 240]);
        let db = 20.0 * (middle / full).log10();
        assert!((db + 3.0).abs() <= 0.5, "{db:.2} dB à mi-fondu");
    }

    #[test]
    fn a_hard_cut_between_two_clips_does_not_click() {
        // Le pire cas : un niveau continu qui saute de +0,5 à −0,5 à la coupe.
        let high = temp_wav("high.wav", 2.0, |_| 0.5);
        let low = temp_wav("low.wav", 2.0, |_| -0.5);
        let commands = vec![
            audio_clip(
                "a",
                "high",
                Flicks::ZERO,
                Flicks::ZERO,
                Flicks::from_seconds(1),
            ),
            audio_clip(
                "b",
                "low",
                Flicks::from_seconds(1),
                Flicks::ZERO,
                Flicks::from_seconds(1),
            ),
        ];
        let files = [("high", high.as_path()), ("low", low.as_path())];
        let jump = |left: &[f32]| {
            left[at(1.0) - 480..at(1.0) + 480]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0f32, f32::max)
        };
        // Micro-fondus de 3 ms (par défaut) : plus de marche, pic sous le seuil.
        let smooth = jump(&render(timeline(&files, commands.clone()), 2.0));
        assert!(smooth < 0.02, "pic {smooth} à la coupe");
        // Désactivés (réglage Avancé) : la marche est bien là (le test voit les clics).
        let mut raw = commands;
        raw.push(Command::SetSequenceSettings(SetSequenceSettings {
            width: None,
            height: None,
            fps: None,
            auto_settings: None,
            conform: None,
            micro_fades: Some(false),
        }));
        let step = jump(&render(timeline(&files, raw), 2.0));
        assert!(step > 0.5, "marche {step} sans micro-fondus");
    }

    /// 440 Hz pendant 2 s, puis 880 Hz pendant 2 s (un fichier par test : ils tournent en
    /// parallèle).
    fn two_tones(name: &str) -> std::path::PathBuf {
        temp_wav(name, 4.0, |i| {
            let freq = if i < at(2.0) { 440.0 } else { 880.0 };
            sine(freq)(i)
        })
    }

    /// Instant (s) où le son passe à l'aigu : premier pas de 10 ms au-dessus de 660 Hz.
    fn switch_time(left: &[f32], from: f64) -> f64 {
        let step = 480;
        let mut i = at(from);
        while i + step < left.len() {
            if frequency(&left[i..i + step]) > 660.0 {
                return i as f64 / f64::from(RATE);
            }
            i += step;
        }
        f64::NAN
    }

    #[test]
    fn speed_200_then_50_percent_keeps_sync_and_pitch() {
        let wav = two_tones("tones-speed.wav");
        for (rate, duration) in [(2.0f32, 2.0f64), (0.5, 8.0)] {
            let timeline = timeline(
                &[("m", &wav)],
                vec![
                    audio_clip(
                        "c",
                        "m",
                        Flicks::ZERO,
                        Flicks::ZERO,
                        Flicks::from_seconds(4),
                    ),
                    Command::SetClipSpeed(SetClipSpeed {
                        clips: vec![ClipId::new("c")],
                        rate,
                        ripple: true,
                    }),
                ],
            );
            let clip = timeline.sequence.tracks[1].clips[0].clone();
            assert!((clip.duration.as_seconds_f64() - duration).abs() < 0.04);
            // Ce que l'image montrerait : la bascule du média (2 s) sur la timeline.
            let expected = clip
                .local_at_source(Flicks::from_seconds(2))
                .as_seconds_f64();
            let left = render(timeline, duration);
            let measured = switch_time(&left, 0.1);
            assert!(
                (measured - expected).abs() < 0.04,
                "vitesse {rate} : bascule à {measured:.3} s au lieu de {expected:.3} s"
            );
            // Hauteur conservée : 440 Hz avant, 880 Hz après.
            let low = frequency(&left[at(expected * 0.2)..at(expected * 0.8)]);
            let high = frequency(&left[at(expected + 0.2)..at(expected + 0.6)]);
            assert!((low - 440.0).abs() < 12.0, "vitesse {rate} : {low:.0} Hz");
            assert!((high - 880.0).abs() < 20.0, "vitesse {rate} : {high:.0} Hz");
        }
    }

    fn speed_curve(keyframes: Vec<Keyframe<f32>>, sound: Option<SpeedSound>) -> Command {
        Command::SetSpeedCurve(SetSpeedCurve {
            clips: vec![ClipId::new("c")],
            preset: None,
            keyframes: Some(keyframes),
            sound,
            ripple: true,
            keep_duration: false,
        })
    }

    fn key(seconds: f64, value: f32) -> Keyframe<f32> {
        Keyframe {
            tangents: None,
            time: Flicks((seconds * FLICKS_PER_SECOND as f64) as i64),
            value,
            easing: Easing::EaseInOut,
        }
    }

    #[test]
    fn the_sound_of_a_speed_ramp_stays_in_sync_with_the_picture_and_keeps_its_pitch() {
        let wav = two_tones("tones-ramp.wav");
        // Lent puis rapide, rapide puis lent : la bascule du média (2 s) tombe où l'image la montre.
        for (start, end) in [(0.4, 2.5), (2.5, 0.4)] {
            let timeline = timeline(
                &[("m", &wav)],
                vec![
                    audio_clip(
                        "c",
                        "m",
                        Flicks::ZERO,
                        Flicks::ZERO,
                        Flicks::from_seconds(4),
                    ),
                    speed_curve(vec![key(0.0, start), key(3.0, end)], None),
                ],
            );
            let clip = timeline.sequence.tracks[1].clips[0].clone();
            let expected = clip
                .local_at_source(Flicks::from_seconds(2))
                .as_seconds_f64();
            let seconds = clip.duration.as_seconds_f64();
            let left = render(timeline, seconds);
            let measured = switch_time(&left, 0.1);
            assert!(
                (measured - expected).abs() < 0.05,
                "bascule à {measured:.3} s au lieu de {expected:.3} s"
            );
            let low = frequency(&left[at(expected * 0.3)..at(expected * 0.7)]);
            assert!((low - 440.0).abs() < 15.0, "{low:.0} Hz");
        }
    }

    #[test]
    fn a_reversed_clip_plays_its_sound_backwards() {
        let wav = two_tones("tones-reverse.wav");
        let timeline = timeline(
            &[("m", &wav)],
            vec![
                audio_clip(
                    "c",
                    "m",
                    Flicks::ZERO,
                    Flicks::ZERO,
                    Flicks::from_seconds(4),
                ),
                Command::ReverseClip(ReverseClip {
                    clips: vec![ClipId::new("c")],
                    reversed: true,
                }),
            ],
        );
        let left = render(timeline, 4.0);
        // L'aigu (fin du média) d'abord, puis le grave.
        let first = frequency(&left[at(0.5)..at(1.5)]);
        let second = frequency(&left[at(2.5)..at(3.5)]);
        assert!((first - 880.0).abs() < 20.0, "{first:.0} Hz");
        assert!((second - 440.0).abs() < 12.0, "{second:.0} Hz");
    }

    #[test]
    fn a_cut_sound_is_silent_while_the_speed_is_not_normal() {
        let wav = two_tones("tones-mute.wav");
        let commands = |sound| {
            vec![
                audio_clip(
                    "c",
                    "m",
                    Flicks::ZERO,
                    Flicks::ZERO,
                    Flicks::from_seconds(4),
                ),
                speed_curve(vec![key(0.0, 1.0), key(1.0, 1.0), key(2.0, 0.5)], sound),
            ]
        };
        let muted = render(
            timeline(&[("m", &wav)], commands(Some(SpeedSound::Mute))),
            3.0,
        );
        let followed = render(timeline(&[("m", &wav)], commands(None)), 3.0);
        // À 100 % (première seconde) le son est là ; ensuite, coupé.
        assert!(rms(&muted[at(0.2)..at(0.8)]) > 0.1);
        assert!(rms(&muted[at(2.2)..at(2.8)]) < 1e-4);
        assert!(rms(&followed[at(2.2)..at(2.8)]) > 0.1);
    }

    /// Le mixage stéréo complet de la séquence de 0 à `seconds` (gauche, droite).
    fn render_stereo(timeline: Arc<Timeline>, seconds: f64) -> (Vec<f32>, Vec<f32>) {
        let mut mix = SequenceMix::new(RATE, 2);
        mix.set_timeline(timeline);
        mix.seek(Flicks::ZERO);
        let frames = (seconds * f64::from(RATE)) as usize;
        let (mut left, mut right) = (Vec::new(), Vec::new());
        while left.len() < frames {
            for f in mix.next_block().as_chunks::<2>().0 {
                left.push(f[0]);
                right.push(f[1]);
            }
        }
        left.truncate(frames);
        right.truncate(frames);
        (left, right)
    }

    fn track_mix(volume_db: Option<f32>, pan: Option<f32>) -> Command {
        Command::SetTrackState(SetTrackState {
            track: TrackId::new("s.a1"),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db,
            pan,
            role: None,
            ducking: None,
        })
    }

    #[test]
    fn panning_a_track_right_silences_its_left_channel_and_track_volume_scales_it() {
        let wav = temp_wav("pan.wav", 2.0, sine(440.0));
        let clip = audio_clip(
            "c",
            "m",
            Flicks::ZERO,
            Flicks::ZERO,
            Flicks::from_seconds(2),
        );
        let plain = render_stereo(timeline(&[("m", &wav)], vec![clip.clone()]), 1.0);
        let panned = render_stereo(
            timeline(&[("m", &wav)], vec![clip, track_mix(Some(-6.0), Some(1.0))]),
            1.0,
        );
        let middle = at(0.2)..at(0.8);
        assert!(rms(&panned.0[middle.clone()]) < 1e-4);
        let ratio = rms(&panned.1[middle.clone()]) / rms(&plain.1[middle]);
        // −6 dB ≈ moitié de l'amplitude.
        assert!((ratio - 0.501).abs() < 0.01, "rapport {ratio}");
    }

    #[test]
    fn noise_reduction_keeps_the_sound_in_sync_with_the_picture() {
        // Un clic isolé à 0,5 s : il doit ressortir au même instant malgré le retard de RNNoise.
        let click = at(0.5);
        let wav = temp_wav(
            "click.wav",
            1.0,
            move |i| if i == click { 0.9 } else { 0.0 },
        );
        let clip = audio_clip(
            "c",
            "m",
            Flicks::ZERO,
            Flicks::ZERO,
            Flicks::from_seconds(1),
        );
        // Nettoyage presque nul (le son reste celui d'origine) mais actif : le retard de RNNoise est compensé.
        let nr = Command::SetCleanVoice(SetCleanVoice {
            clips: vec![ClipId::new("c")],
            amount: 0.01,
        });
        let out = render(timeline(&[("m", &wav)], vec![clip, nr]), 1.0);
        let loudest = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| i)
            .unwrap_or(0);
        assert!(
            loudest.abs_diff(click) <= 2,
            "clic à {loudest}, attendu {click}"
        );
    }

    // --- Ducking (2026-11-25) : la musique baisse en direct sous la piste de voix. -----------

    /// Musique : un niveau continu de 0,25 sur 4 s (sa moyenne sur une fenêtre = son niveau,
    /// même quand la voix, un sinus de 1 kHz de moyenne nulle, s'y ajoute).
    const MUSIC: f32 = 0.25;

    /// Voix (piste `s.a1`, rôle Voix) posée à `voice_at`, d'une seconde de son ; musique (piste
    /// `s.a2`) sur toute la séquence, avec ou sans ducking. `edits` : commandes en plus.
    fn ducking_timeline(
        name: &str,
        voice_at: Flicks,
        ducking: bool,
        edits: Vec<Command>,
    ) -> Arc<Timeline> {
        let voice = temp_wav(&format!("{name}-voice.wav"), 1.0, sine(1000.0));
        let music = temp_wav(&format!("{name}-music.wav"), 4.0, |_| f64::from(MUSIC));
        let state = |track: &str, role, ducking| {
            Command::SetTrackState(SetTrackState {
                track: TrackId::new(track),
                muted: None,
                solo: None,
                locked: None,
                name: None,
                volume_db: None,
                pan: None,
                role,
                ducking,
            })
        };
        let mut commands = vec![
            Command::AddTrack(AddTrack {
                id: TrackId::new("s.a2"),
                kind: editor_core::model::TrackKind::Audio,
                index: None,
                name: None,
            }),
            audio_clip(
                "voice",
                "v",
                voice_at,
                Flicks::ZERO,
                Flicks::from_seconds(1),
            ),
            Command::AddClip(AddClip {
                id: ClipId::new("music"),
                media: MediaId::new("m"),
                track: TrackId::new("s.a2"),
                at: Flicks::ZERO,
                source_in: None,
                duration: None,
                mode: None,
            }),
            state("s.a1", Some(editor_core::model::TrackRole::Voice), None),
            state(
                "s.a2",
                None,
                Some(DuckingChange {
                    enabled: Some(ducking),
                    ..DuckingChange::default()
                }),
            ),
        ];
        commands.extend(edits);
        timeline(&[("v", &voice), ("m", &music)], commands)
    }

    /// Niveau de la musique autour de `second` (moyenne sur 10 ms, 10 périodes de la voix).
    fn music_level(left: &[f32], second: f64) -> f32 {
        let window = &left[at(second)..at(second) + 480];
        window.iter().sum::<f32>() / window.len() as f32
    }

    fn db(level: f32) -> f32 {
        20.0 * (level / MUSIC).log10()
    }

    #[test]
    fn the_music_goes_down_while_the_voice_speaks_and_comes_back_after() {
        let left = render(
            ducking_timeline("duck", Flicks::from_seconds(1), true, vec![]),
            4.0,
        );
        assert!(db(music_level(&left, 0.5)).abs() < 0.1, "avant la voix");
        assert!(
            (db(music_level(&left, 1.5)) + 12.0).abs() < 0.2,
            "sous la voix"
        );
        // Détection en avance (50 ms) : déjà presque en bas quand la voix commence.
        let onset = db(music_level(&left, 1.0));
        assert!(onset < -9.0, "{onset:.1} dB au premier mot");
        // Maintien de 250 ms et remontée de 500 ms : revenue bien avant 3 s.
        assert!(db(music_level(&left, 3.2)).abs() < 0.1, "après la voix");
    }

    #[test]
    fn moving_the_voice_clip_moves_the_ducking_with_nothing_else_to_do() {
        let moved = Command::MoveClip(MoveClip {
            clip: ClipId::new("voice"),
            track: None,
            at: Flicks::from_seconds(2),
        });
        let left = render(
            ducking_timeline("duck-move", Flicks::from_seconds(1), true, vec![moved]),
            4.0,
        );
        assert!(
            db(music_level(&left, 1.5)).abs() < 0.1,
            "plus de voix à 1,5 s"
        );
        assert!(
            (db(music_level(&left, 2.5)) + 12.0).abs() < 0.2,
            "voix à 2,5 s"
        );
    }

    #[test]
    fn without_ducking_the_voice_changes_nothing_to_the_music() {
        let left = render(
            ducking_timeline("duck-off", Flicks::from_seconds(1), false, vec![]),
            4.0,
        );
        for second in [0.5, 1.2, 1.5, 2.5] {
            assert!(db(music_level(&left, second)).abs() < 0.1, "à {second} s");
        }
    }

    #[test]
    fn playback_resumed_anywhere_gives_the_same_samples_as_the_export() {
        let timeline = ducking_timeline("duck-seek", Flicks::from_seconds(1), true, vec![]);
        // L'export mixe depuis le début ; le lecteur reprend après un seek, en pleine voix puis
        // pendant la remontée.
        let export = render(Arc::clone(&timeline), 4.0);
        for second in [1.5, 2.4] {
            let mut mix = SequenceMix::new(RATE, 2);
            mix.set_timeline(Arc::clone(&timeline));
            let from = Flicks(FLICKS_PER_SECOND * (second * 10.0) as i64 / 10);
            mix.seek(from);
            let mut played = Vec::new();
            while played.len() < at(1.0) {
                played.extend(mix.next_block().as_chunks::<2>().0.iter().map(|f| f[0]));
            }
            let worst = played[..at(1.0)]
                .iter()
                .zip(&export[at(second)..])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 1e-3, "écart {worst} après un seek à {second} s");
        }
    }

    /// Mesure sur de vrais médias : la voix française des fixtures (9 s, blancs de 1,5 s) et le sinus
    /// de 440 Hz bouclé en musique. Gain de la musique = 1 - |avec ducking - sans| / musique seule
    /// (la voix, jamais baissée, s'annule dans la différence), par fenêtres de 50 ms.
    #[test]
    fn on_real_french_speech_the_music_is_12_db_lower_while_speaking_than_in_the_pauses() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/fixtures");
        let voice = fixtures.join("speech-fr-silences.wav");
        let music = fixtures.join("sine-440.mp3");
        let state = |track: &str, muted, ducking| {
            Command::SetTrackState(SetTrackState {
                track: TrackId::new(track),
                muted,
                solo: None,
                locked: None,
                name: None,
                volume_db: None,
                pan: None,
                role: Some(if track == "s.a1" {
                    editor_core::model::TrackRole::Voice
                } else {
                    editor_core::model::TrackRole::Music
                }),
                ducking: Some(DuckingChange {
                    enabled: Some(ducking),
                    ..DuckingChange::default()
                }),
            })
        };
        let seconds = 9.0;
        let render_with = |muted: (bool, bool), ducking: bool| {
            let mut commands = vec![
                Command::AddTrack(AddTrack {
                    id: TrackId::new("s.a2"),
                    kind: editor_core::model::TrackKind::Audio,
                    index: None,
                    name: None,
                }),
                audio_clip(
                    "voice",
                    "v",
                    Flicks::ZERO,
                    Flicks::ZERO,
                    Flicks::from_seconds(9),
                ),
            ];
            for i in 0..3 {
                commands.push(Command::AddClip(AddClip {
                    id: ClipId::new(format!("music-{i}")),
                    media: MediaId::new("m"),
                    track: TrackId::new("s.a2"),
                    at: Flicks::from_seconds(3 * i),
                    source_in: None,
                    duration: None,
                    mode: None,
                }));
            }
            commands.push(state("s.a1", Some(muted.0), false));
            commands.push(state("s.a2", Some(muted.1), ducking));
            render(timeline(&[("v", &voice), ("m", &music)], commands), seconds)
        };
        let ducked = render_with((false, false), true);
        let plain = render_with((false, false), false);
        let music_only = render_with((true, false), false);
        let voice_only = render_with((false, true), false);

        let window = at(0.05);
        let (mut under_voice, mut in_pauses) = (Vec::new(), Vec::new());
        let mut silent_for = 0usize;
        for i in (0..at(seconds) - window).step_by(window) {
            let range = i..i + window;
            let difference: Vec<f32> = ducked[range.clone()]
                .iter()
                .zip(&plain[range.clone()])
                .map(|(a, b)| a - b)
                .collect();
            let gain = 1.0 - rms(&difference) / rms(&music_only[range.clone()]);
            let gain_db = 20.0 * gain.max(1e-6).log10();
            let speaking = 20.0 * rms(&voice_only[range]).log10() > -35.0;
            silent_for = if speaking { 0 } else { silent_for + 1 };
            // Une fenêtre au-delà de la musique (fin des 3 s du sinus) ne dit rien.
            if rms(&music_only[i..i + window]) < 0.01 {
                continue;
            }
            if speaking {
                under_voice.push(gain_db);
            } else if silent_for * window >= at(0.9) {
                // Plus de 0,9 s de blanc : maintien (0,25 s) et remontée (0,5 s) finis.
                in_pauses.push(gain_db);
            }
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let (speech_db, pause_db) = (mean(&under_voice), mean(&in_pauses));
        eprintln!(
            "musique sous la voix : {speech_db:.2} dB ({} fenêtres), dans les blancs : {pause_db:.2} dB ({} fenêtres)",
            under_voice.len(),
            in_pauses.len()
        );
        assert!(!under_voice.is_empty() && !in_pauses.is_empty());
        assert!(
            (speech_db + 12.0).abs() < 1.5,
            "{speech_db:.2} dB sous la voix"
        );
        assert!(pause_db.abs() < 0.5, "{pause_db:.2} dB dans les blancs");
    }

    // --- Latence d'une modification pendant la lecture (2026-11-25). -----------------------

    #[test]
    fn replacing_the_timeline_remixes_the_queued_sound_without_moving_the_clock() {
        let wav = temp_wav("remix.wav", 4.0, sine(440.0));
        let clip = audio_clip(
            "c",
            "m",
            Flicks::ZERO,
            Flicks::ZERO,
            Flicks::from_seconds(4),
        );
        let softer = Command::SetTrackState(SetTrackState {
            track: TrackId::new("s.a1"),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db: Some(-12.0),
            pan: None,
            role: None,
            ducking: None,
        });
        let loud = timeline(&[("m", &wav)], vec![clip.clone()]);
        let soft = timeline(&[("m", &wav)], vec![clip, softer]);

        // Une carte simulée : 0,75 s mixées, dont 0,25 s déjà jouées.
        let mut mix = SequenceMix::new(RATE, 2);
        mix.set_timeline(Arc::clone(&loud));
        mix.seek(Flicks::ZERO);
        let mut queue: VecDeque<f32> = VecDeque::new();
        while queue.len() < at(0.75) * 2 {
            queue.extend(mix.next_block());
        }
        let mut played: Vec<f32> = queue.drain(..at(0.25) * 2).collect();
        // Modification : il ne reste dans la file que le coussin de 50 ms.
        let cushion = at(0.05);
        mix.replace_timeline(Arc::clone(&soft), cushion, at(0.005), |keep| {
            queue.split_off(keep * 2).into()
        });
        assert_eq!(queue.len(), cushion * 2, "le son en attente est retiré");
        while queue.len() < at(1.0) * 2 {
            queue.extend(mix.next_block());
        }
        played.extend(queue.drain(..));
        let left: Vec<f32> = played.as_chunks::<2>().0.iter().map(|f| f[0]).collect();

        // Même instant à la même frame qu'une lecture continue (l'horloge ne saute pas) : l'ancien
        // son jusqu'au bout du coussin, le nouveau après le fondu de 5 ms.
        let before = render(loud, 1.25);
        let after = render(soft, 1.25);
        let junction = at(0.30);
        let worst = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0f32, f32::max)
        };
        assert!(worst(&left[..junction], &before[..junction]) < 1e-6);
        let settled = junction + at(0.005);
        assert!(worst(&left[settled..], &after[settled..]) < 1e-4);
        // Pas de clic au raccord : aucune marche plus grande que la pente du sinus.
        let step = left[junction - 48..settled + 48]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(step < 0.035, "marche de {step} au raccord");
    }

    // --- Avant / après du nettoyage de la voix (US-7.2). ----------------------------------

    /// Voix bruitée : un sinus de 440 Hz dans un souffle blanc (générateur fixe, même fichier à
    /// chaque test).
    fn noisy_voice(name: &str) -> std::path::PathBuf {
        let noise = move |i: usize| {
            let x = (i as u64 + 1).wrapping_mul(6_364_136_223_846_793_005);
            ((x >> 33) as f64 / f64::from(u32::MAX >> 1) * 2.0 - 1.0) * 0.2
        };
        let tone = sine(440.0);
        temp_wav(name, 2.0, move |i| tone(i) * 0.6 + noise(i))
    }

    fn cleaned_and_raw(name: &str) -> (Arc<Timeline>, Arc<Timeline>) {
        let wav = noisy_voice(name);
        let clip = audio_clip(
            "c",
            "m",
            Flicks::ZERO,
            Flicks::ZERO,
            Flicks::from_seconds(2),
        );
        let clean = Command::SetCleanVoice(SetCleanVoice {
            clips: vec![ClipId::new("c")],
            amount: 1.0,
        });
        (
            timeline(&[("m", &wav)], vec![clip.clone(), clean]),
            timeline(&[("m", &wav)], vec![clip]),
        )
    }

    fn worst_gap(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn holding_before_after_plays_the_raw_sound_in_sync_and_the_export_stays_cleaned() {
        let (cleaned, raw) = cleaned_and_raw("before-after.wav");
        let export = render(Arc::clone(&cleaned), 1.5);
        let untouched = render(Arc::clone(&raw), 1.5);
        assert!(
            worst_gap(&export, &untouched) > 0.05,
            "le nettoyage change bien le son"
        );

        // Lecture avec le bouton maintenu dès le début : le son brut, calé à l'échantillon près.
        let mut mix = SequenceMix::new(RATE, 2);
        mix.set_timeline(Arc::clone(&cleaned));
        mix.seek(Flicks::ZERO);
        mix.set_clean_voice_bypass(true, 0, 0, |_| Vec::new());
        let mut held = Vec::new();
        while held.len() < at(1.5) {
            held.extend(mix.next_block().as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        assert!(worst_gap(&held[..at(1.5)], &untouched) < 1e-6);

        // L'export du même projet, mixé ensuite, ne voit rien : toujours nettoyé.
        assert_eq!(render(cleaned, 1.5), export);
    }

    #[test]
    fn pressing_before_after_during_playback_remixes_only_past_the_cushion() {
        let (cleaned, raw) = cleaned_and_raw("before-after-live.wav");
        // Une carte simulée : 0,75 s mixées avec le nettoyage, dont 0,25 s déjà jouées.
        let mut mix = SequenceMix::new(RATE, 2);
        mix.set_timeline(Arc::clone(&cleaned));
        mix.seek(Flicks::ZERO);
        let mut queue: VecDeque<f32> = VecDeque::new();
        while queue.len() < at(0.75) * 2 {
            queue.extend(mix.next_block());
        }
        let mut played: Vec<f32> = queue.drain(..at(0.25) * 2).collect();
        // Bouton maintenu : la file ne garde que le coussin de 50 ms, comme après une modification.
        let cushion = at(0.05);
        mix.set_clean_voice_bypass(true, cushion, at(0.005), |keep| {
            queue.split_off(keep * 2).into()
        });
        assert_eq!(queue.len(), cushion * 2, "la file n'est pas rallongée");
        while queue.len() < at(1.0) * 2 {
            queue.extend(mix.next_block());
        }
        played.extend(queue.drain(..));
        let left: Vec<f32> = played.as_chunks::<2>().0.iter().map(|f| f[0]).collect();

        // Nettoyé jusqu'au bout du coussin, brut après le fondu de 5 ms, au même instant.
        let export = render(cleaned, 1.25);
        let untouched = render(raw, 1.25);
        let junction = at(0.30);
        assert!(worst_gap(&left[..junction], &export[..junction]) < 1e-6);
        let settled = junction + at(0.005);
        assert!(worst_gap(&left[settled..], &untouched[settled..]) < 1e-6);
        assert!(mix.clean_voice_bypassed());
    }

    /// Mesure sur la carte son de la machine (ignoré par défaut : `cargo test -p bobine --release
    /// -- --ignored --nocapture edit_latency`) : délai entre une modification de la timeline pendant
    /// la lecture et le moment où le son modifié s'entend, et sous-alimentations de la carte.
    #[test]
    #[ignore]
    fn edit_latency_on_this_machine() {
        let Ok(output) = AudioOutput::open() else {
            eprintln!("pas de carte son");
            return;
        };
        let output = Arc::new(output);
        let rate = f64::from(output.sample_rate());
        let wav = temp_wav("latency.wav", 30.0, sine(440.0));
        let clip = audio_clip(
            "c",
            "m",
            Flicks::ZERO,
            Flicks::ZERO,
            Flicks::from_seconds(30),
        );
        let quiet = Command::SetTrackState(SetTrackState {
            track: TrackId::new("s.a1"),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db: Some(-12.0),
            pan: None,
            role: None,
            ducking: None,
        });
        let loud = timeline(&[("m", &wav)], vec![clip.clone()]);
        let soft = timeline(&[("m", &wav)], vec![clip, quiet]);
        let (tx, rx) = std::sync::mpsc::channel();
        let mixer = Mixer::new(Arc::clone(&output));
        let thread = std::thread::spawn(move || mixer.run(rx));
        tx.send(MixMessage::Timeline(Arc::clone(&loud))).unwrap();
        tx.send(MixMessage::Seek(Flicks::ZERO)).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        output.set_paused(false);
        std::thread::sleep(Duration::from_secs(1));
        let underruns_before = output.underruns();
        let mut latencies = Vec::new();
        let mut depths = Vec::new();
        for i in 0..20 {
            let queued = output.queued_frames() as f64;
            depths.push(queued / rate * 1000.0);
            let sent = std::time::Instant::now();
            let next = if i % 2 == 0 { &soft } else { &loud };
            tx.send(MixMessage::Timeline(Arc::clone(next))).unwrap();
            // La file la plus basse vue juste après l'envoi : si elle a chuté, le son en attente a
            // été retiré, et le nouveau son suit ce qui restait. Sinon, il suit toute la file.
            let (mut lowest, mut lowest_at) = (queued, 0.0);
            while sent.elapsed() < Duration::from_millis(100) {
                let now = output.queued_frames() as f64;
                if now < lowest {
                    lowest = now;
                    lowest_at = sent.elapsed().as_secs_f64() * 1000.0;
                }
                std::thread::sleep(Duration::from_micros(100));
            }
            let (waited, ahead) = if lowest < queued / 2.0 {
                (lowest_at, lowest)
            } else {
                (0.0, queued)
            };
            let heard =
                waited + ahead / rate * 1000.0 + output.output_latency().as_secs_f64() * 1000.0;
            latencies.push(heard);
            std::thread::sleep(Duration::from_millis(250));
        }
        let underruns = output.underruns() - underruns_before;
        tx.send(MixMessage::Shutdown).unwrap();
        thread.join().unwrap();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let max = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
        eprintln!(
            "{} Hz, sortie {:.1} ms ; file avant la modification {:.0} ms ; modification entendue après {:.0} ms en moyenne, {:.0} ms au pire ; {} sous-alimentations pendant 20 modifications",
            rate,
            output.output_latency().as_secs_f64() * 1000.0,
            mean(&depths),
            mean(&latencies),
            max(&latencies),
            underruns
        );
    }
}
