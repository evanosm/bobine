//! Encodage (M4) : chaque encodeur disponible sur la machine produit un fichier relisible, et
//! les réglages demandés se retrouvent dans le fichier (knowledge/05 : « vérification
//! automatisée avec ffprobe » ; on lit le fichier avec la même bibliothèque que ffprobe).

#![allow(clippy::unwrap_used)] // code de test

use editor_core::Rational;
use editor_media::{
    AudioCodec, AudioEncodeConfig, Container, Muxer, RateControl, VideoEncodeConfig,
    available_video_encoders,
};
use ffmpeg_next as ff;
use std::path::{Path, PathBuf};

fn out_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("bobine-encode-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Image de test : un dégradé qui change à chaque frame (l'encodeur ne peut pas tricher).
fn frame(width: u32, height: u32, index: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&[
                ((x + index * 4) % 256) as u8,
                ((y + index * 2) % 256) as u8,
                ((x ^ y) % 256) as u8,
                255,
            ]);
        }
    }
    data
}

fn video_config(encoder: &str, ten_bit: bool) -> VideoEncodeConfig {
    VideoEncodeConfig {
        encoder: encoder.into(),
        width: 640,
        height: 360,
        fps: Rational::new_unchecked(30, 1),
        ten_bit,
        rate_control: RateControl::Cbr,
        bitrate: 4_000_000,
        max_bitrate: None,
        quality: 23,
        gop: 30,
        b_frames: 0,
        profile: None,
    }
}

/// Écrit `seconds` secondes : images de test et un la à 440 Hz en stéréo 48 kHz.
fn write(
    path: &Path,
    container: Container,
    video: Option<&VideoEncodeConfig>,
    audio: Option<&AudioEncodeConfig>,
    seconds: u32,
) {
    let mut muxer = Muxer::create(path, container, video, audio).unwrap();
    let fps = 30;
    let samples_per_frame = 48_000 / fps;
    for i in 0..seconds * fps {
        if let Some(v) = video {
            muxer
                .write_video(&frame(v.width, v.height, i), false)
                .unwrap();
        }
        if audio.is_some() {
            let block: Vec<f32> = (0..samples_per_frame)
                .flat_map(|n| {
                    let t = f64::from(i * samples_per_frame + n) / 48_000.0;
                    let s = (t * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.25;
                    [s, s]
                })
                .collect();
            muxer.write_audio(&block).unwrap();
        }
    }
    muxer.finish().unwrap();
}

/// Ce que dit le fichier de lui-même.
struct Probed {
    video_codec: Option<String>,
    width: u32,
    height: u32,
    fps: f64,
    frames: u64,
    bit_rate: i64,
    audio_codec: Option<String>,
    sample_rate: u32,
    channels: u16,
    duration: f64,
}

fn probe(path: &Path) -> Probed {
    ff::init().unwrap();
    let mut input = ff::format::input(path).unwrap();
    let mut probed = Probed {
        video_codec: None,
        width: 0,
        height: 0,
        fps: 0.0,
        frames: 0,
        bit_rate: input.bit_rate(),
        audio_codec: None,
        sample_rate: 0,
        channels: 0,
        duration: input.duration() as f64 / f64::from(ff::ffi::AV_TIME_BASE),
    };
    let mut video_index = None;
    for stream in input.streams() {
        let params = stream.parameters();
        let context = ff::codec::context::Context::from_parameters(params.clone()).unwrap();
        match params.medium() {
            ff::media::Type::Video => {
                let decoder = context.decoder().video().unwrap();
                probed.video_codec = Some(format!("{:?}", decoder.id()));
                probed.width = decoder.width();
                probed.height = decoder.height();
                // Cadence nominale (r_frame_rate) : la moyenne dépend de la durée de la dernière image.
                let rate = stream.rate();
                probed.fps = f64::from(rate.numerator()) / f64::from(rate.denominator());
                video_index = Some(stream.index());
            }
            ff::media::Type::Audio => {
                let decoder = context.decoder().audio().unwrap();
                probed.audio_codec = Some(format!("{:?}", decoder.id()));
                probed.sample_rate = decoder.rate();
                probed.channels = decoder.channels();
            }
            _ => {}
        }
    }
    if let Some(index) = video_index {
        for (stream, _) in input.packets() {
            if stream.index() == index {
                probed.frames += 1;
            }
        }
    }
    probed
}

#[test]
fn at_least_one_h264_encoder_works_on_this_machine() {
    let encoders = available_video_encoders();
    assert!(
        encoders
            .iter()
            .any(|e| e.codec == editor_media::VideoCodec::H264),
        "aucun encodeur H.264 utilisable : {encoders:?}"
    );
}

#[test]
fn every_available_encoder_writes_the_requested_size_rate_and_length() {
    let encoders = available_video_encoders();
    eprintln!(
        "encodeurs disponibles : {:?}",
        encoders.iter().map(|e| &e.name).collect::<Vec<_>>()
    );
    for encoder in encoders {
        let container = if encoder.name.starts_with("prores") {
            Container::Mov
        } else {
            Container::Mp4
        };
        let path = out_dir().join(format!("{}.{}", encoder.name, container.extension()));
        let config = video_config(&encoder.name, encoder.name.starts_with("prores"));
        let audio = AudioEncodeConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate: 192_000,
        };
        write(&path, container, Some(&config), Some(&audio), 2);
        let p = probe(&path);
        assert_eq!((p.width, p.height), (640, 360), "{}", encoder.name);
        assert!(
            (p.fps - 30.0).abs() < 0.01,
            "{} : {} fps",
            encoder.name,
            p.fps
        );
        // Durée exacte : 60 images, aucune perdue ni ajoutée.
        assert_eq!(p.frames, 60, "{}", encoder.name);
        assert_eq!(p.audio_codec.as_deref(), Some("AAC"), "{}", encoder.name);
        assert_eq!((p.sample_rate, p.channels), (48_000, 2), "{}", encoder.name);
        assert!(
            (p.duration - 2.0).abs() < 0.05,
            "{} : {} s",
            encoder.name,
            p.duration
        );
    }
}

#[test]
fn the_requested_bitrate_ends_up_in_the_file() {
    let encoders = available_video_encoders();
    let Some(encoder) = encoders
        .iter()
        .find(|e| e.codec == editor_media::VideoCodec::H264)
    else {
        return;
    };
    let path = out_dir().join("bitrate.mp4");
    let mut config = video_config(&encoder.name, false);
    config.bitrate = 3_000_000;
    write(&path, Container::Mp4, Some(&config), None, 4);
    let p = probe(&path);
    assert_eq!(p.video_codec.as_deref(), Some("H264"));
    // Un débit cible n'est jamais exact au bit près : ±40 % sur 4 s d'images de synthèse.
    let ratio = p.bit_rate as f64 / 3_000_000.0;
    assert!(
        (0.6..1.4).contains(&ratio),
        "débit {} b/s pour 3 Mb/s demandés",
        p.bit_rate
    );
}

#[test]
fn audio_only_files_are_written_as_wav_or_mp3() {
    for (container, codec, expected) in [
        (Container::Wav, AudioCodec::Pcm, "PCM_S24LE"),
        (Container::Mp3, AudioCodec::Mp3, "MP3"),
    ] {
        let path = out_dir().join(format!("audio.{}", container.extension()));
        let audio = AudioEncodeConfig {
            codec,
            sample_rate: 48_000,
            channels: 2,
            bitrate: 320_000,
        };
        write(&path, container, None, Some(&audio), 2);
        let p = probe(&path);
        assert_eq!(p.audio_codec.as_deref(), Some(expected));
        assert_eq!(p.video_codec, None);
        assert!(
            (p.duration - 2.0).abs() < 0.1,
            "{expected} : {} s",
            p.duration
        );
    }
}

/// Le profil, la profondeur de couleur et le format audio demandés se retrouvent dans le
/// fichier (knowledge/05 : tout paramètre modifié est vérifié automatiquement).
#[test]
fn profile_bit_depth_and_audio_format_end_up_in_the_file() {
    let encoders = available_video_encoders();
    let Some(hevc) = encoders
        .iter()
        .find(|e| e.codec == editor_media::VideoCodec::Hevc && e.ten_bit)
    else {
        return;
    };
    let path = out_dir().join("hevc10.mov");
    let mut config = video_config(&hevc.name, true);
    config.gop = 15;
    let audio = AudioEncodeConfig {
        codec: AudioCodec::Pcm,
        sample_rate: 44_100,
        channels: 1,
        bitrate: 0,
    };
    write(&path, Container::Mov, Some(&config), Some(&audio), 1);

    ff::init().unwrap();
    let input = ff::format::input(&path).unwrap();
    for stream in input.streams() {
        let context = ff::codec::context::Context::from_parameters(stream.parameters()).unwrap();
        match stream.parameters().medium() {
            ff::media::Type::Video => {
                let decoder = context.decoder().video().unwrap();
                assert_eq!(format!("{:?}", decoder.id()), "HEVC");
                let format = format!("{:?}", decoder.format());
                assert!(format.contains("10"), "format {format} : pas en 10 bits");
                assert_eq!(format!("{:?}", decoder.color_space()), "BT709");
                assert_eq!(format!("{:?}", decoder.color_range()), "MPEG");
            }
            ff::media::Type::Audio => {
                let decoder = context.decoder().audio().unwrap();
                assert_eq!(format!("{:?}", decoder.id()), "PCM_S24LE");
                assert_eq!((decoder.rate(), decoder.channels()), (44_100, 1));
            }
            _ => {}
        }
    }
}

#[test]
fn an_h264_profile_ends_up_in_the_file() {
    let encoders = available_video_encoders();
    let Some(encoder) = encoders.iter().find(|e| {
        e.codec == editor_media::VideoCodec::H264 && e.profiles.contains(&"main".to_owned())
    }) else {
        return;
    };
    let path = out_dir().join("h264-main.mp4");
    let mut config = video_config(&encoder.name, false);
    config.profile = Some("main".into());
    write(&path, Container::Mp4, Some(&config), None, 1);
    ff::init().unwrap();
    let input = ff::format::input(&path).unwrap();
    let stream = input.streams().best(ff::media::Type::Video).unwrap();
    let context = ff::codec::context::Context::from_parameters(stream.parameters()).unwrap();
    let decoder = context.decoder().video().unwrap();
    assert_eq!(
        format!("{:?}", decoder.profile()),
        "H264(Main)",
        "{}",
        encoder.name
    );
}

#[test]
fn every_available_encoder_accepts_b_frames_as_in_the_export_presets() {
    // Les préréglages d'export demandent 2 images B ; VideoToolbox les ratait (pts < dts).
    for encoder in available_video_encoders() {
        if encoder.name.starts_with("prores") {
            continue;
        }
        let mut config = video_config(&encoder.name, false);
        config.b_frames = 2;
        let path = out_dir().join(format!("{}-bframes.mp4", encoder.name));
        let mut muxer = Muxer::create(&path, Container::Mp4, Some(&config), None).unwrap();
        for i in 0..30 {
            muxer
                .write_video(&frame(config.width, config.height, i), false)
                .unwrap_or_else(|e| panic!("{} : {e:?}", encoder.name));
        }
        muxer
            .finish()
            .unwrap_or_else(|e| panic!("{} : {e:?}", encoder.name));
        assert_eq!(probe(&path).frames, 30, "{}", encoder.name);
    }
}
