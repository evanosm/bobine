//! Version web d'un partage (`docs/compte/partage.md` §9) : un MP4 que tous les navigateurs
//! lisent pendant le téléchargement, et son affiche JPEG, faits SUR LA MACHINE (plus de
//! conversion côté serveur).
//!
//! - `inspect_for_web` puis `web_plan` : un export déjà lisible (MP4, H.264 `yuv420p`, AAC ou
//!   sans son, 1080p au plus, ~ 12 Mb/s au plus) part tel quel ; s'il n'a que le mauvais
//!   conteneur (MOV) ou l'index en fin de fichier, il est recopié sans réencodage (`remux_faststart`).
//! - Sinon `transcode_for_web` : H.264 High par l'encodeur des exports (matériel d'abord, jamais
//!   libx264 : FFmpeg LGPL), 1080p au plus, côtés pairs, ~ 8 Mb/s, AAC 160 kb/s, BT.709,
//!   `faststart`, cadence constante (60 i/s au plus), rotation d'affichage appliquée.
//! - `poster_jpeg` : l'image à 10 % de la durée, 1280 px de large au plus.
//!
//! Limite : une source HDR (HLG, PQ) est ramenée en 8 bits BT.709 SANS adaptation des tons.

use crate::MediaError;
use crate::decode::{DecoderOptions, VideoDecoder};
use crate::encode::{
    AudioCodec, AudioEncodeConfig, EncoderInfo, Muxer, RateControl, VideoCodec, VideoEncodeConfig,
};
use crate::ffi;
use crate::input::open_input;
use crate::probe::probe;
use crate::proxy::to_ffmpeg_frame;
use editor_core::{Flicks, Rational};
use ffmpeg_next as ff;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Débit au-delà duquel un export est réencodé (la page lit en continu sur une connexion moyenne).
pub const WEB_MAX_BITRATE: u64 = 12_000_000;
/// Débit visé d'une version web fabriquée.
pub const WEB_BITRATE: u64 = 8_000_000;
pub const WEB_AUDIO_BITRATE: u64 = 160_000;
/// Largeur maximale de l'affiche.
pub const POSTER_MAX_WIDTH: u32 = 1280;
const WEB_MAX_FPS: u32 = 60;

/// Ce qu'on sait d'un fichier pour décider de sa version web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFacts {
    /// Conteneur MP4 (pas MOV) : extension `.mp4` / `.m4v` et marque autre que QuickTime.
    pub mp4: bool,
    pub video_codec: String,
    pub pixel_format: String,
    /// Taille à l'affichage (rotation appliquée).
    pub width: u32,
    pub height: u32,
    pub hdr: bool,
    /// Codec de chaque piste son, dans l'ordre.
    pub audio_codecs: Vec<String>,
    /// Débit moyen du fichier (taille × 8 / durée), en bits/s.
    pub bitrate: u64,
    /// Index (`moov`) avant les données (`mdat`) : lecture possible avant la fin du téléchargement.
    pub index_first: bool,
}

/// Ce qu'il faut faire d'un export avant de l'envoyer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebPlan {
    /// Envoyé tel quel.
    AsIs,
    /// Recopié sans réencodage dans un MP4 `faststart` (MOV, index en fin, pistes en trop).
    Remux,
    /// Réencodé en local.
    Transcode,
}

/// Dans le cadre 1080p, à l'horizontale (1920 × 1080) comme à la verticale (1080 × 1920).
pub fn fits_1080p(width: u32, height: u32) -> bool {
    width.max(height) <= 1920 && width.min(height) <= 1080
}

pub fn web_plan(facts: &WebFacts) -> WebPlan {
    let audio_ok = facts.audio_codecs.first().is_none_or(|c| c == "aac");
    let streams_ok = facts.video_codec == "h264"
        && facts.pixel_format == "yuv420p"
        && !facts.hdr
        && audio_ok
        && fits_1080p(facts.width, facts.height)
        && facts.bitrate <= WEB_MAX_BITRATE;
    if !streams_ok {
        WebPlan::Transcode
    } else if facts.mp4 && facts.index_first && facts.audio_codecs.len() <= 1 {
        WebPlan::AsIs
    } else {
        WebPlan::Remux
    }
}

/// Taille de la version web : dans le cadre 1080p, proportions gardées, jamais agrandie,
/// côtés pairs (H.264 en 4:2:0).
pub fn web_size(width: u32, height: u32) -> (u32, u32) {
    let (long, short) = (width.max(height).max(1), width.min(height).max(1));
    // Le facteur le plus serré des deux côtés, en fraction entière pour rester exact.
    let (num, den) = if u64::from(long) * 1080 > u64::from(short) * 1920 {
        (1920, long)
    } else {
        (1080, short)
    };
    let scale = |v: u32| {
        let v = if num < den {
            (u64::from(v) * u64::from(num) / u64::from(den)) as u32
        } else {
            v
        };
        (v / 2 * 2).max(2)
    };
    (scale(width), scale(height))
}

/// Taille de l'affiche : 1280 px de large au plus, proportions gardées, côtés pairs.
pub fn poster_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1), height.max(1));
    let (w2, h2) = if w > POSTER_MAX_WIDTH {
        (
            POSTER_MAX_WIDTH,
            (u64::from(h) * u64::from(POSTER_MAX_WIDTH) / u64::from(w)) as u32,
        )
    } else {
        (w, h)
    };
    ((w2 / 2 * 2).max(2), (h2 / 2 * 2).max(2))
}

/// Réglages de l'encodeur d'une version web : le premier encodeur H.264 de la liste (le
/// catalogue est trié matériel d'abord, comme le mode Auto des exports), débit variable si
/// l'encodeur le prend (sinon constant), profil High s'il est réglable.
pub fn web_encoder(
    encoders: &[EncoderInfo],
    width: u32,
    height: u32,
    fps: Rational,
) -> Option<VideoEncodeConfig> {
    let encoder = encoders.iter().find(|e| e.codec == VideoCodec::H264)?;
    let rate_control = if encoder.rate_controls.contains(&RateControl::Vbr) {
        RateControl::Vbr
    } else {
        RateControl::Cbr
    };
    // Une image clé toutes les 2 s : un saut dans la page ne décode pas trop loin.
    let gop = (fps.num * 2 / fps.den.max(1)).clamp(1, 600);
    Some(VideoEncodeConfig {
        encoder: encoder.name.clone(),
        width,
        height,
        fps,
        ten_bit: false,
        rate_control,
        bitrate: WEB_BITRATE,
        max_bitrate: Some(WEB_MAX_BITRATE),
        quality: 23,
        gop,
        b_frames: 0,
        profile: encoder
            .profiles
            .iter()
            .any(|p| p == "high")
            .then(|| "high".to_owned()),
    })
}

/// Cadence de la version web : celle de la source, 60 i/s au plus.
pub fn web_fps(source: Rational) -> Rational {
    if u64::from(source.num) > u64::from(WEB_MAX_FPS) * u64::from(source.den.max(1))
        || source.num == 0
    {
        Rational::new_unchecked(WEB_MAX_FPS, 1)
    } else {
        source
    }
}

/// L'index (`moov`) vient-il avant les données (`mdat`) ? Lecture des seuls en-têtes des boîtes
/// de premier niveau du fichier. `false` si aucune des deux n'est trouvée.
pub fn index_before_data(reader: &mut (impl Read + Seek)) -> std::io::Result<bool> {
    let end = reader.seek(SeekFrom::End(0))?;
    let mut at = 0u64;
    // 64 boîtes au plus : un MP4 en a une poignée au premier niveau.
    for _ in 0..64 {
        if at + 8 > end {
            break;
        }
        reader.seek(SeekFrom::Start(at))?;
        let mut head = [0u8; 8];
        reader.read_exact(&mut head)?;
        let size32 = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        let kind = &head[4..8];
        let size = match size32 {
            // Jusqu'à la fin du fichier.
            0 => end - at,
            // Taille sur 64 bits juste après le type.
            1 => {
                let mut large = [0u8; 8];
                reader.read_exact(&mut large)?;
                u64::from_be_bytes(large)
            }
            n => u64::from(n),
        };
        match kind {
            b"moov" => return Ok(true),
            b"mdat" => return Ok(false),
            _ => {}
        }
        if size < 8 {
            break;
        }
        at += size;
    }
    Ok(false)
}

/// Sonde un export pour sa version web.
pub fn inspect_for_web(path: &Path) -> Result<WebFacts, MediaError> {
    let info = probe(path)?;
    let video = info
        .video
        .as_ref()
        .ok_or_else(|| MediaError::NoVideoStream {
            path: path.to_owned(),
        })?;
    let (width, height) = video.display_size();
    let input = open_input(path)?;
    let audio_codecs = input
        .streams()
        .filter(|s| s.parameters().medium() == ff::media::Type::Audio)
        .map(|s| s.parameters().id().name().to_owned())
        .collect();
    let quicktime = input
        .metadata()
        .get("major_brand")
        .is_some_and(|b| b.trim() == "qt");
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let open = |e: std::io::Error| MediaError::Open {
        path: path.to_owned(),
        message: e.to_string(),
    };
    let mut file = std::fs::File::open(path).map_err(open)?;
    let bytes = file.metadata().map_err(open)?.len();
    let index_first = index_before_data(&mut file).map_err(open)?;
    let seconds = info.duration.as_seconds_f64().max(0.001);
    Ok(WebFacts {
        mp4: matches!(extension.as_str(), "mp4" | "m4v") && !quicktime,
        video_codec: video.codec.clone(),
        pixel_format: video.pixel_format.clone(),
        width,
        height,
        hdr: video.hdr,
        audio_codecs,
        bitrate: (bytes as f64 * 8.0 / seconds) as u64,
        index_first,
    })
}

/// Recopie la première vidéo et le premier son de `input` dans un MP4 `faststart`, sans
/// réencodage. `output` est supprimé en cas d'échec.
pub fn remux_faststart(input: &Path, output: &Path) -> Result<(), MediaError> {
    let result = remux(input, output);
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

fn remux(input: &Path, output: &Path) -> Result<(), MediaError> {
    crate::init()?;
    let mut ictx = open_input(input)?;
    let pick = |kind: ff::media::Type| {
        ictx.streams()
            .filter(|s| {
                s.parameters().medium() == kind
                    && !s
                        .disposition()
                        .contains(ff::format::stream::Disposition::ATTACHED_PIC)
            })
            .map(|s| s.index())
            .next()
    };
    let video = pick(ff::media::Type::Video).ok_or_else(|| MediaError::NoVideoStream {
        path: input.to_owned(),
    })?;
    let chosen: Vec<usize> = [Some(video), pick(ff::media::Type::Audio)]
        .into_iter()
        .flatten()
        .collect();
    let mut octx = ff::format::output_as(output, "mp4").map_err(|e| MediaError::Open {
        path: output.to_owned(),
        message: e.to_string(),
    })?;
    // Index d'entrée → (index de sortie, base de temps d'entrée).
    let mut map: Vec<(usize, usize, ff::Rational)> = Vec::new();
    for (out_index, &index) in chosen.iter().enumerate() {
        let stream = ictx
            .stream(index)
            .ok_or_else(|| MediaError::decode("stream vanished"))?;
        let mut out = octx
            .add_stream(ff::encoder::find(ff::codec::Id::None))
            .map_err(MediaError::decode)?;
        // Les paramètres portent aussi la matrice de rotation : une vidéo verticale le reste.
        out.set_parameters(stream.parameters());
        ffi::clear_codec_tag(&mut out);
        out.set_time_base(stream.time_base());
        map.push((index, out_index, stream.time_base()));
    }
    let mut options = ff::Dictionary::new();
    options.set("movflags", "+faststart");
    octx.write_header_with(options)
        .map_err(MediaError::decode)?;
    for (stream, mut packet) in ictx.packets() {
        let Some(&(_, out_index, in_base)) = map.iter().find(|(i, _, _)| *i == stream.index())
        else {
            continue;
        };
        let out_base = octx
            .stream(out_index)
            .map(|s| s.time_base())
            .unwrap_or(in_base);
        packet.set_stream(out_index);
        packet.rescale_ts(in_base, out_base);
        packet.set_position(-1);
        packet
            .write_interleaved(&mut octx)
            .map_err(MediaError::decode)?;
    }
    octx.write_trailer().map_err(MediaError::decode)
}

/// Une version web arrêtée par l'utilisateur (`cancelled`).
pub fn is_cancelled(error: &MediaError) -> bool {
    matches!(error, MediaError::Decode { message } if message == CANCELLED)
}

const CANCELLED: &str = "web version cancelled";

/// Fabrique la version web de `input` dans `output` avec l'encodeur `video` (taille, cadence et
/// débit de `web_encoder`). `progress` reçoit l'avancement dans [0, 1] ; `cancelled` arrête tout
/// et supprime `output` (comme toute erreur).
pub fn transcode_for_web(
    input: &Path,
    output: &Path,
    video: &VideoEncodeConfig,
    progress: &mut dyn FnMut(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), MediaError> {
    let result = transcode(input, output, video, progress, cancelled);
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

fn transcode(
    input: &Path,
    output: &Path,
    config: &VideoEncodeConfig,
    progress: &mut dyn FnMut(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), MediaError> {
    let _span = tracing::info_span!("share.web_version", encoder = %config.encoder).entered();
    let info = probe(input)?;
    let duration = info.duration;
    let fps = config.fps;
    let audio_config = AudioEncodeConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate: WEB_AUDIO_BITRATE,
    };
    let mut audio = if info.audio_stream_count > 0 {
        Some(crate::audio::AudioDecoder::open(input, 0, 48_000, 2)?)
    } else {
        None
    };
    let mut muxer =
        Muxer::create_faststart(output, Some(config), audio.as_ref().map(|_| &audio_config))?;
    let (pixel, width, height) = muxer
        .video_input()
        .ok_or_else(|| MediaError::decode("no video track"))?;
    let mut decoder = VideoDecoder::open(input, DecoderOptions::default())?;
    let mut scaler: Option<ff::software::scaling::Context> = None;
    let frame_duration = Flicks::from_frame(1, fps);
    let mut current = None;
    let mut upcoming = decoder.next_frame()?;
    let mut index: i64 = 0;
    let mut audio_written = 0u64; // échantillons par canal
    let samples_until = |t: Flicks| (t.as_seconds_f64().max(0.0) * 48_000.0) as u64;

    loop {
        if cancelled() {
            return Err(MediaError::decode(CANCELLED));
        }
        let time = Flicks::from_frame(index, fps);
        // Cadence constante : à chaque instant n / fps, la dernière image déjà commencée.
        while upcoming.as_ref().is_some_and(|f| f.pts <= time) {
            current = upcoming.take();
            upcoming = decoder.next_frame()?;
        }
        let ended = upcoming.is_none()
            && current
                .as_ref()
                .is_none_or(|f: &crate::decode::VideoFrame| time >= f.pts + frame_duration);
        if ended || (duration > Flicks::ZERO && time >= duration) {
            break;
        }
        let Some(frame) = current.as_ref().or(upcoming.as_ref()) else {
            break;
        };
        let quarters = (frame.rotation_degrees.rem_euclid(360) / 90) as u32;
        // Taille stockée avant rotation : la rotation se fait après la mise à l'échelle.
        let (scaled_w, scaled_h) = if quarters % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        };
        let source = to_ffmpeg_frame(frame);
        let scaler = match &mut scaler {
            Some(s) => s,
            None => {
                let mut s = ff::software::scaling::Context::get(
                    source.format(),
                    frame.width,
                    frame.height,
                    pixel,
                    scaled_w,
                    scaled_h,
                    ff::software::scaling::Flags::BICUBIC,
                )
                .map_err(MediaError::decode)?;
                ffi::scaler_yuv_to(
                    &mut s,
                    frame.color.matrix,
                    frame.color.full_range,
                    false,
                    false,
                );
                scaler.insert(s)
            }
        };
        let mut scaled = ff::frame::Video::empty();
        scaler
            .run(&source, &mut scaled)
            .map_err(MediaError::decode)?;
        let ready = if quarters == 0 {
            scaled
        } else {
            rotate_frame(&scaled, quarters)
        };
        // Le son un peu en avance sur l'image : le mux entrelace les deux.
        if let Some(decoder) = audio.as_mut() {
            let wanted = samples_until(time + frame_duration);
            while audio_written < wanted {
                match decoder.next_chunk()? {
                    Some(chunk) => {
                        audio_written += chunk.samples.len() as u64 / 2;
                        muxer.write_audio(&chunk.samples)?;
                    }
                    None => {
                        audio = None;
                        break;
                    }
                }
            }
        }
        muxer.write_frame(ready)?;
        index += 1;
        if duration > Flicks::ZERO {
            progress((time.0 as f64 / duration.0 as f64).clamp(0.0, 1.0));
        }
    }
    // Le reste du son, jusqu'à la fin de l'image.
    if let Some(decoder) = audio.as_mut() {
        let wanted = samples_until(Flicks::from_frame(index, fps));
        while audio_written < wanted {
            let Some(chunk) = decoder.next_chunk()? else {
                break;
            };
            let left = ((wanted - audio_written) * 2) as usize;
            let take = chunk.samples.len().min(left);
            audio_written += take as u64 / 2;
            muxer.write_audio(&chunk.samples[..take])?;
        }
    }
    muxer.finish()?;
    progress(1.0);
    Ok(())
}

/// Tourne d'un quart de tour (sens horaire), `quarters` fois, un plan d'image compact de
/// `width` × `height` éléments de `element` octets (1 pour Y, 2 pour l'UV entrelacé du NV12).
pub fn rotate_plane(
    plane: &[u8],
    width: usize,
    height: usize,
    element: usize,
    quarters: u32,
) -> Vec<u8> {
    let mut out = vec![0u8; width * height * element];
    let (out_w, _) = if quarters % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    for y in 0..height {
        for x in 0..width {
            let (ox, oy) = match quarters % 4 {
                1 => (height - 1 - y, x),
                2 => (width - 1 - x, height - 1 - y),
                3 => (y, width - 1 - x),
                _ => (x, y),
            };
            let from = (y * width + x) * element;
            let to = (oy * out_w + ox) * element;
            out[to..to + element].copy_from_slice(&plane[from..from + element]);
        }
    }
    out
}

/// Tourne une image NV12 ou YUV 4:2:0 planaire (8 bits).
fn rotate_frame(frame: &ff::frame::Video, quarters: u32) -> ff::frame::Video {
    let (w, h) = (frame.width(), frame.height());
    let (rw, rh) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = ff::frame::Video::new(frame.format(), rw, rh);
    let nv12 = frame.format() == ff::format::Pixel::NV12;
    for plane in 0..frame.planes() {
        let element = if nv12 && plane == 1 { 2 } else { 1 };
        let (pw, ph) = (
            frame.plane_width(plane) as usize,
            frame.plane_height(plane) as usize,
        );
        let stride = frame.stride(plane);
        let data = frame.data(plane);
        let compact: Vec<u8> = (0..ph)
            .flat_map(|row| {
                data[row * stride..row * stride + pw * element]
                    .iter()
                    .copied()
            })
            .collect();
        let turned = rotate_plane(&compact, pw, ph, element, quarters);
        let (tw, th) = if quarters % 2 == 1 {
            (ph, pw)
        } else {
            (pw, ph)
        };
        let out_stride = out.stride(plane);
        let target = out.data_mut(plane);
        for row in 0..th {
            let line = &turned[row * tw * element..(row + 1) * tw * element];
            target[row * out_stride..row * out_stride + line.len()].copy_from_slice(line);
        }
    }
    out
}

/// Affiche JPEG : l'image à 10 % de la durée, 1280 px de large au plus, rotation appliquée.
/// `output` est supprimé en cas d'échec.
pub fn poster_jpeg(input: &Path, output: &Path) -> Result<(), MediaError> {
    let result = poster(input, output);
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

fn poster(input: &Path, output: &Path) -> Result<(), MediaError> {
    crate::init()?;
    let info = probe(input)?;
    let mut decoder = VideoDecoder::open(
        input,
        DecoderOptions {
            hardware: false,
            keep_10bit: false,
        },
    )?;
    let at = Flicks(info.duration.0 / 10);
    let frame = match decoder.seek(at)? {
        Some(frame) => frame,
        None => decoder
            .next_frame()?
            .ok_or_else(|| MediaError::decode("no frame for the poster"))?,
    };
    let quarters = (frame.rotation_degrees.rem_euclid(360) / 90) as u32;
    let (shown_w, shown_h) = if quarters % 2 == 1 {
        (frame.height, frame.width)
    } else {
        (frame.width, frame.height)
    };
    let (pw, ph) = poster_size(shown_w, shown_h);
    let (sw, sh) = if quarters % 2 == 1 {
        (ph, pw)
    } else {
        (pw, ph)
    };
    let source = to_ffmpeg_frame(&frame);
    let pixel = ff::format::Pixel::YUVJ420P;
    let mut scaler = ff::software::scaling::Context::get(
        source.format(),
        frame.width,
        frame.height,
        pixel,
        sw,
        sh,
        ff::software::scaling::Flags::BICUBIC,
    )
    .map_err(MediaError::decode)?;
    // JPEG : BT.601 plage complète.
    ffi::scaler_yuv_to(
        &mut scaler,
        frame.color.matrix,
        frame.color.full_range,
        true,
        true,
    );
    let mut scaled = ff::frame::Video::empty();
    scaler
        .run(&source, &mut scaled)
        .map_err(MediaError::decode)?;
    let mut image = if quarters == 0 {
        scaled
    } else {
        rotate_frame(&scaled, quarters)
    };
    let codec = ff::encoder::find(ff::codec::Id::MJPEG)
        .ok_or_else(|| MediaError::decode("mjpeg encoder not found"))?;
    let mut settings = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(MediaError::decode)?;
    settings.set_width(pw);
    settings.set_height(ph);
    settings.set_format(pixel);
    settings.set_time_base(ff::Rational(1, 25));
    settings.set_flags(ff::codec::Flags::QSCALE);
    // Échelle de quantification 3 (2 = meilleure) × FF_QP2LAMBDA (118).
    settings.set_global_quality(3 * 118);
    let mut encoder = settings.open_as(codec).map_err(MediaError::decode)?;
    image.set_pts(Some(0));
    image.set_quality(3 * 118);
    encoder.send_frame(&image).map_err(MediaError::decode)?;
    encoder.send_eof().map_err(MediaError::decode)?;
    let mut packet = ff::Packet::empty();
    encoder
        .receive_packet(&mut packet)
        .map_err(MediaError::decode)?;
    let data = packet
        .data()
        .ok_or_else(|| MediaError::decode("empty poster"))?;
    std::fs::write(output, data).map_err(|e| MediaError::Open {
        path: output.to_owned(),
        message: e.to_string(),
    })
}

/// Image RGBA (non prémultipliée, opaque) encodée en JPEG en mémoire, pour les images envoyées
/// au modèle (`look_sequence`) : 8 à 10 fois plus légère qu'un PNG d'image de vidéo, sous la
/// limite de taille des requêtes du proxy de crédits (hotfix 0.8.0). Côtés ramenés au pair
/// (le 4:2:0 du JPEG l'exige).
pub fn jpeg_from_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MediaError> {
    crate::init()?;
    if width < 2 || height < 2 || rgba.len() < (width * height * 4) as usize {
        return Err(MediaError::decode("image too small for a jpeg"));
    }
    let (out_w, out_h) = (width & !1, height & !1);
    let mut source = ff::frame::Video::new(ff::format::Pixel::RGBA, width, height);
    // Les lignes du cadre FFmpeg peuvent être plus longues que l'image (alignement) : copie ligne à ligne.
    let stride = source.stride(0);
    let row = width as usize * 4;
    for y in 0..height as usize {
        source.data_mut(0)[y * stride..y * stride + row]
            .copy_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    let pixel = ff::format::Pixel::YUVJ420P;
    let mut scaler = ff::software::scaling::Context::get(
        ff::format::Pixel::RGBA,
        width,
        height,
        pixel,
        out_w,
        out_h,
        ff::software::scaling::Flags::BICUBIC,
    )
    .map_err(MediaError::decode)?;
    let mut image = ff::frame::Video::empty();
    scaler
        .run(&source, &mut image)
        .map_err(MediaError::decode)?;
    let codec = ff::encoder::find(ff::codec::Id::MJPEG)
        .ok_or_else(|| MediaError::decode("mjpeg encoder not found"))?;
    let mut settings = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(MediaError::decode)?;
    settings.set_width(out_w);
    settings.set_height(out_h);
    settings.set_format(pixel);
    settings.set_time_base(ff::Rational(1, 25));
    settings.set_flags(ff::codec::Flags::QSCALE);
    // Échelle de quantification 4 × FF_QP2LAMBDA (118) : textes lisibles, une trentaine de Ko à 512 px.
    settings.set_global_quality(4 * 118);
    let mut encoder = settings.open_as(codec).map_err(MediaError::decode)?;
    image.set_pts(Some(0));
    image.set_quality(4 * 118);
    encoder.send_frame(&image).map_err(MediaError::decode)?;
    encoder.send_eof().map_err(MediaError::decode)?;
    let mut packet = ff::Packet::empty();
    encoder
        .receive_packet(&mut packet)
        .map_err(MediaError::decode)?;
    packet
        .data()
        .map(<[u8]>::to_vec)
        .ok_or_else(|| MediaError::decode("empty jpeg"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn an_rgba_frame_becomes_a_small_jpeg_even_with_odd_sides() {
        let (w, h) = (513u32, 289u32);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| [(i % 251) as u8, (i % 97) as u8, (i % 13 * 19) as u8, 255])
            .collect();
        let jpeg = jpeg_from_rgba(&rgba, w, h).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "JPEG start marker");
        assert!(jpeg.len() < rgba.len() / 4, "{} bytes", jpeg.len());
        assert!(jpeg_from_rgba(&rgba[..10], w, h).is_err());
    }

    fn facts() -> WebFacts {
        WebFacts {
            mp4: true,
            video_codec: "h264".into(),
            pixel_format: "yuv420p".into(),
            width: 1920,
            height: 1080,
            hdr: false,
            audio_codecs: vec!["aac".into()],
            bitrate: 8_000_000,
            index_first: true,
        }
    }

    #[test]
    fn a_1080p_h264_mp4_with_its_index_first_is_sent_as_is() {
        assert_eq!(web_plan(&facts()), WebPlan::AsIs);
        let vertical = WebFacts {
            width: 1080,
            height: 1920,
            audio_codecs: vec![],
            ..facts()
        };
        assert_eq!(web_plan(&vertical), WebPlan::AsIs);
    }

    #[test]
    fn a_compatible_file_in_a_mov_or_with_its_index_at_the_end_is_copied_without_reencoding() {
        let mov = WebFacts {
            mp4: false,
            ..facts()
        };
        assert_eq!(web_plan(&mov), WebPlan::Remux);
        let index_last = WebFacts {
            index_first: false,
            ..facts()
        };
        assert_eq!(web_plan(&index_last), WebPlan::Remux);
        let two_tracks = WebFacts {
            audio_codecs: vec!["aac".into(), "aac".into()],
            ..facts()
        };
        assert_eq!(web_plan(&two_tracks), WebPlan::Remux);
    }

    #[test]
    fn prores_hevc_4k_10_bits_hdr_a_high_bitrate_or_pcm_sound_are_reencoded() {
        let cases = [
            WebFacts {
                video_codec: "prores".into(),
                ..facts()
            },
            WebFacts {
                video_codec: "hevc".into(),
                ..facts()
            },
            WebFacts {
                width: 3840,
                height: 2160,
                ..facts()
            },
            WebFacts {
                pixel_format: "yuv420p10le".into(),
                ..facts()
            },
            WebFacts {
                hdr: true,
                ..facts()
            },
            WebFacts {
                bitrate: 20_000_000,
                ..facts()
            },
            WebFacts {
                audio_codecs: vec!["pcm_s24le".into()],
                ..facts()
            },
        ];
        for case in cases {
            assert_eq!(web_plan(&case), WebPlan::Transcode, "{case:?}");
        }
    }

    #[test]
    fn the_web_version_fits_1080p_keeps_the_ratio_and_has_even_sides() {
        assert_eq!(web_size(3840, 2160), (1920, 1080));
        assert_eq!(web_size(2160, 3840), (1080, 1920));
        assert_eq!(web_size(1280, 720), (1280, 720));
        // 21:9 large : la largeur limite.
        assert_eq!(web_size(5120, 2160), (1920, 810));
        // Carré 4K : le petit côté limite.
        assert_eq!(web_size(2160, 2160), (1080, 1080));
        let (w, h) = web_size(1921, 1083);
        assert_eq!((w % 2, h % 2), (0, 0));
        assert_eq!(poster_size(1920, 1080), (1280, 720));
        assert_eq!(poster_size(1080, 1920), (1080, 1920));
    }

    fn encoder(
        name: &str,
        codec: VideoCodec,
        rates: &[RateControl],
        profiles: &[&str],
    ) -> EncoderInfo {
        EncoderInfo {
            name: name.into(),
            label: name.into(),
            codec,
            hardware: true,
            rate_controls: rates.to_vec(),
            b_frames: false,
            ten_bit: false,
            profiles: profiles.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn the_web_version_takes_the_first_h264_encoder_of_the_export_list_in_high_profile() {
        use RateControl::*;
        let fps = Rational::new_unchecked(30, 1);
        let mac = [
            encoder("hevc_videotoolbox", VideoCodec::Hevc, &[Cbr, Vbr], &[]),
            encoder(
                "h264_videotoolbox",
                VideoCodec::H264,
                &[Cbr, Vbr],
                &["main", "high"],
            ),
        ];
        let config = web_encoder(&mac, 1920, 1080, fps).unwrap();
        assert_eq!(config.encoder, "h264_videotoolbox");
        assert_eq!(
            (
                config.rate_control,
                config.bitrate,
                config.profile.as_deref(),
                config.gop
            ),
            (Vbr, WEB_BITRATE, Some("high"), 60)
        );
        // Windows sans carte : Media Foundation, profil laissé à l'encodeur.
        let windows = [encoder(
            "h264_mf",
            VideoCodec::H264,
            &[Cbr, Vbr, Quality],
            &[],
        )];
        let config = web_encoder(&windows, 1280, 720, fps).unwrap();
        assert_eq!((config.encoder.as_str(), config.profile), ("h264_mf", None));
        // Linux sans encodeur matériel : OpenH264, débit constant seulement.
        let linux = [encoder("libopenh264", VideoCodec::H264, &[Cbr], &["high"])];
        assert_eq!(
            web_encoder(&linux, 1280, 720, fps).unwrap().rate_control,
            Cbr
        );
        assert!(web_encoder(&[], 1280, 720, fps).is_none());
        // Jamais libx264 : il n'est pas dans le catalogue de l'app (FFmpeg LGPL).
        assert!(
            crate::known_encoders()
                .iter()
                .all(|e| !e.name.contains("x264"))
        );
    }

    #[test]
    fn a_frame_rate_above_60_is_brought_back_to_60() {
        assert_eq!(
            web_fps(Rational::new_unchecked(120, 1)),
            Rational::new_unchecked(60, 1)
        );
        let ntsc = Rational::new_unchecked(30_000, 1001);
        assert_eq!(web_fps(ntsc), ntsc);
    }

    fn mp4_box(kind: &[u8; 4], body: usize) -> Vec<u8> {
        let mut b = ((8 + body) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend(std::iter::repeat_n(0u8, body));
        b
    }

    #[test]
    fn the_index_position_is_read_from_the_top_level_boxes() {
        let first = [
            mp4_box(b"ftyp", 16),
            mp4_box(b"moov", 40),
            mp4_box(b"mdat", 100),
        ]
        .concat();
        assert!(index_before_data(&mut Cursor::new(first)).unwrap());
        let last = [
            mp4_box(b"ftyp", 16),
            mp4_box(b"mdat", 100),
            mp4_box(b"moov", 40),
        ]
        .concat();
        assert!(!index_before_data(&mut Cursor::new(last)).unwrap());
        // `mdat` en taille 64 bits (fichier de plus de 4 Go) avant l'index.
        let mut large = mp4_box(b"ftyp", 8);
        large.extend_from_slice(&1u32.to_be_bytes());
        large.extend_from_slice(b"mdat");
        large.extend_from_slice(&24u64.to_be_bytes());
        large.extend_from_slice(&[0u8; 8]);
        large.extend(mp4_box(b"moov", 8));
        assert!(!index_before_data(&mut Cursor::new(large)).unwrap());
        assert!(!index_before_data(&mut Cursor::new(vec![0u8; 3])).unwrap());
    }

    #[test]
    fn a_quarter_turn_moves_each_pixel_clockwise() {
        // 3 × 2 :  a b c / d e f  →  d a / e b / f c
        let plane = b"abcdef";
        assert_eq!(rotate_plane(plane, 3, 2, 1, 1), b"daebfc");
        assert_eq!(rotate_plane(plane, 3, 2, 1, 2), b"fedcba");
        assert_eq!(rotate_plane(plane, 3, 2, 1, 3), b"cfbead");
        // UV entrelacé : les paires restent ensemble.
        assert_eq!(rotate_plane(b"uUvV", 2, 1, 2, 1), b"uUvV");
        assert_eq!(rotate_plane(b"uUvV", 2, 1, 2, 2), b"vVuU");
    }
}
