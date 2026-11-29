//! Version web d'un partage (`docs/compte/partage.md` §9) sur de vrais fichiers : un export déjà
//! lisible part tel quel ou recopié, un ProRes est réencodé par l'encodeur H.264 de la machine,
//! l'affiche est un JPEG, et un arrêt ne laisse aucun fichier.

#![allow(clippy::unwrap_used)] // code de test

use editor_core::Rational;
use editor_media::{
    AudioCodec, AudioEncodeConfig, Container, Muxer, RateControl, VideoCodec, VideoEncodeConfig,
    WebPlan, available_video_encoders, inspect_for_web, poster_jpeg, probe, remux_faststart,
    transcode_for_web, web_cancelled, web_encoder, web_fps, web_plan, web_size,
};
use std::path::{Path, PathBuf};

fn out_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("bobine-web-tests").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

/// Une seconde à 30 i/s, avec un son AAC stéréo.
fn write(path: &Path, container: Container, encoder: &str, width: u32, height: u32) {
    let video = VideoEncodeConfig {
        encoder: encoder.into(),
        width,
        height,
        fps: Rational::new_unchecked(30, 1),
        ten_bit: encoder.starts_with("prores"),
        rate_control: RateControl::Cbr,
        bitrate: 2_000_000,
        max_bitrate: None,
        quality: 23,
        gop: 30,
        b_frames: 0,
        profile: None,
    };
    let audio = AudioEncodeConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate: 128_000,
    };
    let mut muxer = Muxer::create(path, container, Some(&video), Some(&audio)).unwrap();
    for i in 0..30 {
        muxer.write_video(&frame(width, height, i), false).unwrap();
        muxer.write_audio(&vec![0.1f32; 1600 * 2]).unwrap();
    }
    muxer.finish().unwrap();
}

fn h264_encoder() -> Option<String> {
    available_video_encoders()
        .into_iter()
        .find(|e| e.codec == VideoCodec::H264)
        .map(|e| e.name)
}

#[test]
fn an_h264_export_with_its_index_at_the_end_is_copied_then_sent_as_is() {
    let Some(encoder) = h264_encoder() else {
        eprintln!("aucun encodeur H.264 sur cette machine : test sauté");
        return;
    };
    let dir = out_dir("remux");
    let export = dir.join("export.mp4");
    write(&export, Container::Mp4, &encoder, 640, 360);
    // L'export de Bobine écrit l'index à la fin : recopie sans réencodage.
    let facts = inspect_for_web(&export).unwrap();
    assert_eq!(
        (facts.video_codec.as_str(), facts.index_first),
        ("h264", false)
    );
    assert_eq!(web_plan(&facts), WebPlan::Remux);
    let web = dir.join("web.mp4");
    remux_faststart(&export, &web).unwrap();
    let after = inspect_for_web(&web).unwrap();
    assert!(after.index_first);
    assert_eq!(after.audio_codecs, vec!["aac".to_owned()]);
    assert_eq!(web_plan(&after), WebPlan::AsIs);
}

#[test]
fn a_prores_export_is_reencoded_in_h264_with_aac_index_first_and_gets_a_jpeg_poster() {
    let encoders = available_video_encoders();
    if !encoders.iter().any(|e| e.name == "prores_ks") || h264_encoder().is_none() {
        eprintln!("ProRes ou H.264 absent : test sauté");
        return;
    }
    let dir = out_dir("transcode");
    let export = dir.join("export.mov");
    write(&export, Container::Mov, "prores_ks", 640, 360);
    let facts = inspect_for_web(&export).unwrap();
    assert_eq!(web_plan(&facts), WebPlan::Transcode);

    let (w, h) = web_size(facts.width, facts.height);
    let config = web_encoder(&encoders, w, h, web_fps(Rational::new_unchecked(30, 1))).unwrap();
    let web = dir.join("web.mp4");
    let mut seen = Vec::new();
    transcode_for_web(&export, &web, &config, &mut |p| seen.push(p), &|| false).unwrap();
    let after = inspect_for_web(&web).unwrap();
    assert_eq!(
        (
            after.video_codec.as_str(),
            after.pixel_format.as_str(),
            after.index_first
        ),
        ("h264", "yuv420p", true)
    );
    assert_eq!(after.audio_codecs, vec!["aac".to_owned()]);
    assert_eq!((after.width, after.height), (640, 360));
    assert_eq!(web_plan(&after), WebPlan::AsIs);
    let duration = probe(&web).unwrap().duration.as_seconds_f64();
    assert!((0.9..1.2).contains(&duration), "durée {duration}");
    assert_eq!(seen.last().copied(), Some(1.0));

    let poster = dir.join("poster.jpg");
    poster_jpeg(&web, &poster).unwrap();
    let bytes = std::fs::read(&poster).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xD8], "en-tête JPEG");
}

#[test]
fn stopping_a_web_version_removes_the_partial_file() {
    let encoders = available_video_encoders();
    if !encoders.iter().any(|e| e.name == "prores_ks") || h264_encoder().is_none() {
        return;
    }
    let dir = out_dir("cancel");
    let export = dir.join("export.mov");
    write(&export, Container::Mov, "prores_ks", 320, 240);
    let config = web_encoder(&encoders, 320, 240, Rational::new_unchecked(30, 1)).unwrap();
    let web = dir.join("web.mp4");
    let calls = std::cell::Cell::new(0);
    let error = transcode_for_web(&export, &web, &config, &mut |_| {}, &|| {
        calls.set(calls.get() + 1);
        calls.get() > 5
    })
    .unwrap_err();
    assert!(web_cancelled(&error), "{error}");
    assert!(!web.exists());
}

/// Mesure sur les médias de `just media` (4K H.264, iPhone HEVC 10 bits HLG) : encodeur retenu,
/// durée, taille de sortie. `cargo test -p editor-media --release --test web -- --ignored --nocapture`.
#[test]
#[ignore = "médias de bench/media et mesure de temps"]
fn web_versions_of_the_bench_media() {
    let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/media");
    let encoders = available_video_encoders();
    for name in ["test-4k30-h264.mp4", "test-iphone-hevc10-hlg.mov"] {
        let source = media.join(name);
        if !source.exists() {
            eprintln!("{name} absent (just media)");
            continue;
        }
        let facts = inspect_for_web(&source).unwrap();
        let info = probe(&source).unwrap();
        let (w, h) = web_size(facts.width, facts.height);
        let fps = web_fps(info.video.unwrap().fps);
        let config = web_encoder(&encoders, w, h, fps).unwrap();
        let out = out_dir("bench").join(format!("{name}.web.mp4"));
        let started = std::time::Instant::now();
        transcode_for_web(&source, &out, &config, &mut |_| {}, &|| false).unwrap();
        let after = inspect_for_web(&out).unwrap();
        eprintln!(
            "{name}: plan {:?}, {} → {}x{} en {:.1} s (durée {:.1} s), {} Mo, {:?}",
            web_plan(&facts),
            config.encoder,
            after.width,
            after.height,
            started.elapsed().as_secs_f64(),
            info.duration.as_seconds_f64(),
            std::fs::metadata(&out).unwrap().len() / 1_000_000,
            web_plan(&after),
        );
        poster_jpeg(&out, &out.with_extension("jpg")).unwrap();
    }
}
