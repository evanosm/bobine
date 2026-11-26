//! Décodage audio : FFmpeg décode, puis `swresample` convertit vers le format de sortie
//! (f32 entrelacé, fréquence et nombre de canaux choisis par l'appelant, typiquement ceux
//! de la carte son ou de la séquence).

use crate::MediaError;
use crate::probe::to_rational;
use editor_core::{Flicks, Rational};
use ffmpeg_next as ff;
use std::path::Path;

/// Un bloc d'échantillons décodés. `samples` est entrelacé : [G, D, G, D, …] en stéréo.
#[derive(Debug, Clone)]
pub struct AudioChunk {
    /// Instant du premier échantillon dans le média.
    pub pts: Flicks,
    pub samples: Vec<f32>,
}

pub struct AudioDecoder {
    input: ff::format::context::Input,
    stream_index: usize,
    time_base: Rational,
    decoder: ff::decoder::Audio,
    resampler: Option<ff::software::resampling::Context>,
    out_rate: u32,
    out_channels: u16,
    /// Position du prochain échantillon de sortie, quand le flux n'a pas de timestamp.
    next_pts: Option<Flicks>,
    eof_sent: bool,
    /// Début du flux (unité `time_base`) : le préroll de l'encodeur n'est sauté qu'ici.
    start_ticks: i64,
    /// Échantillons de préroll (fréquence source) encore à sauter.
    pending_skip: usize,
    /// Zéro du média (`media_origin`), retranché des horodatages lus.
    origin: Flicks,
}

impl AudioDecoder {
    /// Ouvre la `stream`-ième piste audio du fichier (0 = la première).
    pub fn open(
        path: &Path,
        stream: usize,
        out_rate: u32,
        out_channels: u16,
    ) -> Result<AudioDecoder, MediaError> {
        crate::init()?;
        let input = crate::input::open_input(path)?;
        let audio_stream = input
            .streams()
            .filter(|s| s.parameters().medium() == ff::media::Type::Audio)
            .nth(stream)
            .ok_or_else(|| MediaError::NoAudioStream {
                path: path.to_owned(),
            })?;
        let stream_index = audio_stream.index();
        let time_base =
            to_rational(audio_stream.time_base()).unwrap_or(Rational::new_unchecked(1, 48_000));
        let start_ticks = match audio_stream.start_time() {
            // AV_NOPTS_VALUE (i64::MIN) = début inconnu : on prend 0.
            i64::MIN => 0,
            t => t,
        };
        let mut context = ff::codec::context::Context::from_parameters(audio_stream.parameters())
            .map_err(MediaError::decode)?;
        crate::ffi::export_skip_samples(&mut context);
        let codec = context.id();
        let decoder = context
            .decoder()
            .audio()
            .map_err(|_| MediaError::UnsupportedCodec {
                path: path.to_owned(),
                codec: format!("{codec:?}"),
            })?;
        let origin = media_origin(&input);
        Ok(AudioDecoder {
            input,
            stream_index,
            time_base,
            decoder,
            resampler: None,
            out_rate,
            out_channels,
            next_pts: None,
            eof_sent: false,
            start_ticks,
            pending_skip: 0,
            origin,
        })
    }

    /// Nombre de canaux du flux source (1 = mono, 2 = stéréo, 6 = 5.1…).
    pub fn source_channels(&self) -> u16 {
        self.decoder.channels()
    }

    /// Va à `time` (au plus proche avant, sur une frame audio). Le prochain bloc commencera
    /// juste avant ou à cet instant.
    pub fn seek(&mut self, time: Flicks) -> Result<(), MediaError> {
        // Seek sur le flux audio (son horodatage) ; repli sur le seek global si refusé.
        let in_file = time + self.origin;
        let ticks = in_file.to_time_base(self.time_base);
        if crate::ffi::seek_stream(&mut self.input, self.stream_index, ticks).is_err() {
            seek_input(&mut self.input, in_file)?;
        }
        self.decoder.flush();
        self.resampler = None;
        self.next_pts = None;
        self.eof_sent = false;
        self.pending_skip = 0;
        Ok(())
    }

    /// Bloc suivant, ou `None` à la fin du fichier.
    pub fn next_chunk(&mut self) -> Result<Option<AudioChunk>, MediaError> {
        let mut decoded = ff::frame::Audio::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {
                    // WAV PCM simple (sans masque de canaux) : FFmpeg donne une disposition
                    // « non précisée » que swresample refuse ensuite (« Input changed »). On
                    // prend la disposition standard pour ce nombre de canaux (bug vu en V4).
                    let layout = decoded.channel_layout();
                    if layout.0.order == ff::ffi::AVChannelOrder::AV_CHANNEL_ORDER_UNSPEC {
                        decoded.set_channel_layout(ff::ChannelLayout::default(layout.channels()));
                    }
                    self.note_skip_samples(&decoded);
                    // Trame entièrement dans le préroll : rien à rendre.
                    if self.pending_skip >= decoded.samples() {
                        self.pending_skip -= decoded.samples();
                        continue;
                    }
                    let skip = std::mem::take(&mut self.pending_skip);
                    return self.resample(&decoded, skip).map(Some);
                }
                Err(ff::Error::Eof) => return Ok(None),
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => {}
                Err(e) => return Err(MediaError::decode(e)),
            }
            if self.eof_sent {
                return Ok(None);
            }
            loop {
                // Un paquet NEUF à chaque lecture : `read` (av_read_frame) ne libère pas
                // l'ancien contenu, qui fuirait pour chaque paquet d'un autre flux ignoré.
                let mut packet = ff::Packet::empty();
                match packet.read(&mut self.input) {
                    Ok(()) if packet.stream() == self.stream_index => {
                        self.decoder
                            .send_packet(&packet)
                            .map_err(MediaError::decode)?;
                        break;
                    }
                    Ok(()) => continue,
                    Err(ff::Error::Eof) => {
                        self.eof_sent = true;
                        self.decoder.send_eof().map_err(MediaError::decode)?;
                        break;
                    }
                    Err(e) => return Err(MediaError::decode(e)),
                }
            }
        }
    }

    /// Préroll de l'encodeur signalé par le décodeur (`export_skip_samples`) : sauté seulement
    /// au vrai début du flux. Après un seek au milieu du fichier, c'est du vrai son.
    fn note_skip_samples(&mut self, decoded: &ff::frame::Audio) {
        let Some(side) = decoded.side_data(ff::frame::side_data::Type::SkipSamples) else {
            return;
        };
        let at_start = decoded
            .timestamp()
            .or(decoded.pts())
            .is_none_or(|ticks| ticks <= self.start_ticks);
        // Les 4 premiers octets (petit-boutiste) = échantillons à sauter au début.
        if let (true, Some(bytes)) = (at_start, side.data().first_chunk::<4>()) {
            self.pending_skip = u32::from_le_bytes(*bytes) as usize;
        }
    }

    /// `skip` : échantillons d'entrée du début de la trame à ne pas rendre (préroll).
    fn resample(
        &mut self,
        decoded: &ff::frame::Audio,
        skip: usize,
    ) -> Result<AudioChunk, MediaError> {
        let mut pts = match decoded.timestamp().or(decoded.pts()) {
            Some(ticks) => Flicks::from_time_base(ticks, self.time_base) - self.origin,
            None => self.next_pts.unwrap_or(Flicks::ZERO),
        };

        let out_format = ff::format::Sample::F32(ff::format::sample::Type::Packed);
        let out_layout = ff::ChannelLayout::default(i32::from(self.out_channels));
        if self.resampler.is_none() {
            self.resampler = Some(
                ff::software::resampling::Context::get(
                    decoded.format(),
                    decoded.channel_layout(),
                    decoded.rate(),
                    out_format,
                    out_layout,
                    self.out_rate,
                )
                .map_err(MediaError::decode)?,
            );
        }
        // Tampon de sortie assez grand pour un changement de fréquence (44,1 → 48 kHz…),
        // sinon swresample garde le surplus en interne et le son prend du retard.
        let capacity =
            decoded.samples() * self.out_rate as usize / decoded.rate().max(1) as usize + 256;
        let mut out = ff::frame::Audio::new(out_format, capacity, out_layout);
        if let Some(resampler) = self.resampler.as_mut() {
            resampler
                .run(decoded, &mut out)
                .map_err(MediaError::decode)?;
        }

        // En « packed », tous les canaux sont dans le plan 0. On convertit les octets en f32.
        let count = out.samples() * usize::from(self.out_channels);
        let mut samples: Vec<f32> = out.data(0)[..count * 4]
            // `as_chunks::<4>` découpe en blocs de 4 octets (taille connue à la compilation).
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_ne_bytes(*b))
            .collect();
        // Préroll : on retire son équivalent à la fréquence de sortie et on avance l'horodatage.
        let skip_out =
            (skip * self.out_rate as usize / decoded.rate().max(1) as usize).min(out.samples());
        if skip_out > 0 {
            samples.drain(..skip_out * usize::from(self.out_channels));
            pts = pts + Flicks::from_samples(skip_out as i64, self.out_rate);
        }
        self.next_pts =
            Some(pts + Flicks::from_samples((out.samples() - skip_out) as i64, self.out_rate));
        Ok(AudioChunk { pts, samples })
    }
}

/// Zéro du média : le début de la vidéo (sinon du premier flux audio). Un MP4 commence à 0, un
/// MPEG-TS (.MTS d'un caméscope, .TS, .M2TS) à l'horloge de l'appareil (parfois des heures).
/// Tous les horodatages lus en sont retranchés, ce qui garde le décalage réel entre son et
/// image. La vidéo d'abord : sinon, quand le son commence quelques ms plus tôt, aucune image ne
/// couvre l'instant 0 et le début du clip est noir. Le son commence alors un peu avant 0.
pub(crate) fn media_origin(input: &ff::format::context::Input) -> Flicks {
    let start_of = |s: &ff::format::stream::Stream| {
        // AV_NOPTS_VALUE (i64::MIN) = début inconnu.
        if s.start_time() == i64::MIN {
            return None;
        }
        Some(Flicks::from_time_base(
            s.start_time(),
            to_rational(s.time_base())?,
        ))
    };
    let video = input
        .streams()
        .best(ff::media::Type::Video)
        .filter(|s| {
            !s.disposition()
                .contains(ff::format::stream::Disposition::ATTACHED_PIC)
        })
        .and_then(|s| start_of(&s));
    let origin = video.or_else(|| {
        input
            .streams()
            .filter(|s| s.parameters().medium() == ff::media::Type::Audio)
            .filter_map(|s| start_of(&s))
            .min()
    });
    // Un début négatif (liste d'édition MP4) reste lu tel quel, comme avant.
    origin
        .filter(|origin| *origin > Flicks::ZERO)
        .unwrap_or(Flicks::ZERO)
}

/// Seek du conteneur à `time` (keyframe précédente), temps du FICHIER (origine comprise).
/// Partagé avec le décodeur vidéo.
pub(crate) fn seek_input(
    input: &mut ff::format::context::Input,
    time: Flicks,
) -> Result<(), MediaError> {
    // FFmpeg attend des microsecondes (AV_TIME_BASE) quand on ne précise pas de flux.
    let micros = (time.0 as i128 * 1_000_000 / editor_core::time::FLICKS_PER_SECOND as i128) as i64;
    input.seek(micros, ..micros).map_err(MediaError::decode)
}
