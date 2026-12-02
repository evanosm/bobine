//! Tests sur les médias versionnés de `tests/fixtures` (générés par `just fixtures`, voir son README).
//! Les vrais bancs de performance (4K, 2 min) restent dans `bench/media` (`just media`).

#![allow(clippy::unwrap_used)] // code de test

use editor_core::Flicks;
use editor_media::{AudioDecoder, DecoderOptions, ProxyCodec, VideoDecoder, probe};
use std::path::PathBuf;

fn media(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    assert!(
        path.exists(),
        "{} absent (lancer `just fixtures`)",
        path.display()
    );
    path
}

fn ms(t: Flicks) -> f64 {
    t.as_seconds_f64() * 1000.0
}

#[test]
fn seeking_returns_the_frame_displayed_at_that_time() {
    let path = media("camera-1080p-h264-aac.mp4");
    let mut decoder = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let frame_ms = 1000.0 / 30.0;
    for target in [1_500.0, 2_345.0, 500.0, 2_900.0] {
        let time =
            Flicks::from_time_base(target as i64, editor_core::Rational::new_unchecked(1, 1000));
        let frame = decoder.seek(time).unwrap().unwrap();
        let delta = target - ms(frame.pts);
        // La frame affichée à `target` commence au plus une frame avant.
        assert!(
            (0.0..frame_ms + 0.5).contains(&delta),
            "seek {target} ms → frame à {} ms",
            ms(frame.pts)
        );
    }
}

#[test]
fn a_small_forward_jump_lands_on_the_same_frame_as_a_real_seek() {
    let path = media("camera-1080p-h264-aac.mp4");
    let at = |ms: i64| Flicks::from_time_base(ms, editor_core::Rational::new_unchecked(1, 1000));
    let mut reference = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let mut follower = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    follower.seek(at(500)).unwrap().unwrap();
    // Petits sauts vers l'avant (scrubbing), puis un saut trop
    // grand (seek classique) et un retour en arrière (seek classique aussi).
    for target in [650, 800, 810, 1_900, 2_700, 1_000] {
        let expected = reference.seek(at(target)).unwrap().unwrap().pts;
        let got = follower
            .seek_forward_unless(at(target), at(2_000), || false)
            .unwrap()
            .unwrap()
            .pts;
        assert_eq!(got, expected, "saut vers {target} ms");
    }
    // La lecture continue sans trou après un saut rattrapé en décodant.
    let after_ref = reference.next_frame().unwrap().unwrap().pts;
    let after = follower.next_frame().unwrap().unwrap().pts;
    assert_eq!(after, after_ref);
}

#[test]
fn audio_is_resampled_to_the_requested_rate_and_lasts_as_long_as_the_file() {
    let path = media("sync-flash-beep.mp4");
    let mut decoder = AudioDecoder::open(&path, 0, 44_100, 2).unwrap();
    let mut samples = 0usize;
    while let Some(chunk) = decoder.next_chunk().unwrap() {
        samples += chunk.samples.len() / 2;
    }
    let seconds = samples as f64 / 44_100.0;
    assert!(
        (seconds - 6.0).abs() < 0.1,
        "durée audio décodée : {seconds} s"
    );
}

/// Le fichier de synchro a un flash blanc ET un bip au début de chaque seconde.
/// On vérifie, côté décodage, que le bip commence bien sur la frame du flash (< 1 frame).
#[test]
fn audio_and_video_timestamps_of_the_sync_clip_match_within_one_frame() {
    let path = media("sync-flash-beep.mp4");

    // Début des bips : premier échantillon fort après un silence.
    let mut decoder = AudioDecoder::open(&path, 0, 48_000, 1).unwrap();
    let mut beeps: Vec<f64> = Vec::new();
    let mut silent_for = usize::MAX;
    while let Some(chunk) = decoder.next_chunk().unwrap() {
        for (i, s) in chunk.samples.iter().enumerate() {
            if s.abs() > 0.1 {
                if silent_for > 4_800 {
                    beeps.push(ms(chunk.pts) + i as f64 * 1000.0 / 48_000.0);
                }
                silent_for = 0;
            } else {
                silent_for = silent_for.saturating_add(1);
            }
        }
    }

    // Début des flashs : frames blanches après des frames noires (luminance moyenne).
    let mut video = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let mut flashes: Vec<f64> = Vec::new();
    let mut was_dark = true;
    while let Some(frame) = video.next_frame().unwrap() {
        let bright = frame
            .y
            .iter()
            .step_by(97)
            .map(|&v| f64::from(v))
            .sum::<f64>()
            / (frame.y.len() / 97) as f64
            > 128.0;
        if bright && was_dark {
            flashes.push(ms(frame.pts));
        }
        was_dark = !bright;
    }

    assert!(beeps.len() >= 5, "{} bips détectés", beeps.len());
    assert_eq!(
        beeps.len(),
        flashes.len(),
        "bips {beeps:?}\nflashs {flashes:?}"
    );
    let frame_ms = 1000.0 / 30.0;
    for (beep, flash) in beeps.iter().zip(&flashes) {
        assert!(
            (beep - flash).abs() < frame_ms,
            "décalage A/V : bip {beep:.1} ms, flash {flash:.1} ms"
        );
    }
}

#[test]
fn a_corrupted_file_gives_a_readable_error_instead_of_a_crash() {
    let path = media("corrupt.mp4");
    // Le fichier tronqué peut s'ouvrir (l'en-tête est là) ; le décodage doit alors s'arrêter
    // proprement. Ce qui compte : aucun panic, et une erreur lisible si erreur il y a.
    match probe(&path) {
        Err(e) => assert!(!e.to_string().is_empty()),
        Ok(_) => {
            if let Ok(mut decoder) = VideoDecoder::open(&path, DecoderOptions::default()) {
                while let Ok(Some(_)) = decoder.next_frame() {}
            }
        }
    }
}

#[test]
fn a_transparent_png_keeps_its_alpha_channel() {
    let path = media("logo-alpha.png");
    let image = editor_media::decode_still_rgba(&path).unwrap();
    assert_eq!((image.width, image.height), (512, 512));
    let alpha_at = |x: usize, y: usize| image.data[(y * 512 + x) * 4 + 3];
    assert_eq!(alpha_at(0, 0), 0, "le coin est transparent");
    let center = alpha_at(256, 256);
    assert!(
        (140..=165).contains(&center),
        "le carré est à ~60 % ({center})"
    );
}

#[test]
fn an_iphone_style_clip_is_detected_as_vertical_hdr_10_bits() {
    let path = media("hdr-hevc10-hlg-vertical.mov");
    let video = probe(&path).unwrap().video.unwrap();
    assert_eq!(video.rotation_degrees.rem_euclid(360), 90);
    assert!(video.hdr);
    assert!(video.pixel_format.contains("10"), "{}", video.pixel_format);
}

#[test]
fn a_variable_frame_rate_clip_is_detected() {
    let path = media("phone-vertical-vfr.mov");
    assert!(probe(&path).unwrap().video.unwrap().variable_frame_rate);
}

#[test]
fn an_iphone_style_clip_decodes_to_10_bits_with_its_rotation_and_hdr_curve() {
    let path = media("hdr-hevc10-hlg-vertical.mov");
    let options = DecoderOptions {
        keep_10bit: true,
        ..DecoderOptions::default()
    };
    let mut decoder = VideoDecoder::open(&path, options).unwrap();
    let frame = decoder.next_frame().unwrap().unwrap();
    assert_eq!(frame.layout, editor_media::PixelLayout::P010);
    assert_eq!(frame.y.len(), 1280 * 720 * 2);
    assert_eq!(frame.rotation_degrees, 90);
    assert_eq!(frame.color.transfer, editor_media::Transfer::Hlg);
    assert_eq!(frame.color.matrix, editor_media::ColorMatrix::Bt2020);
}

#[test]
fn a_vertical_clip_is_edited_at_its_displayed_size() {
    let path = media("hdr-hevc10-hlg-vertical.mov");
    let info = probe(&path).unwrap().to_media_info();
    assert_eq!((info.width, info.height), (720, 1280));
}

#[test]
fn without_10_bit_support_frames_are_converted_to_8_bits() {
    let path = media("hdr-hevc10-hlg-vertical.mov");
    let mut decoder = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let frame = decoder.next_frame().unwrap().unwrap();
    assert_eq!(frame.layout, editor_media::PixelLayout::Nv12);
    assert_eq!(frame.y.len(), 1280 * 720);
}

#[test]
fn a_proxy_is_intra_frame_constant_rate_and_as_long_as_its_source() {
    let source = media("phone-vertical-vfr.mov");
    let dest = std::env::temp_dir().join("editor-media-proxy-test.mov");
    let _ = std::fs::remove_file(&dest);
    let mut last_progress = 0.0;
    editor_media::generate_proxy(
        &source,
        &dest,
        360,
        ProxyCodec::Mjpeg,
        &mut |p| last_progress = p,
        &|| false,
    )
    .unwrap();
    assert_eq!(last_progress, 1.0);

    let original = probe(&source).unwrap();
    let proxy = probe(&dest).unwrap();
    let video = proxy.video.clone().unwrap();
    assert_eq!(video.codec, "mjpeg");
    assert_eq!((video.width, video.height), (640, 360));
    assert!(
        !video.variable_frame_rate,
        "le proxy est à cadence constante"
    );
    let gap = (ms(proxy.duration) - ms(original.duration)).abs();
    assert!(
        gap < 100.0,
        "durées : proxy {:?} / source {:?}",
        proxy.duration,
        original.duration
    );

    // Seek dans le proxy : tombe sur la bonne image sans décoder depuis une keyframe.
    let mut decoder = VideoDecoder::open(&dest, DecoderOptions::default()).unwrap();
    let target = Flicks::from_seconds(2);
    let frame = decoder.seek(target).unwrap().unwrap();
    assert!(frame.pts <= target && target - frame.pts < Flicks::from_frame(1, video.fps));
}

#[test]
fn a_mjpeg_proxy_frame_says_limited_range_and_keeps_the_levels_of_its_source() {
    // Le MJPEG est en plage complète (yuvj420p) ; swscale le ramène en plage limitée en NV12.
    // L'image doit le dire, sinon le rendu l'étire une seconde fois (proxy délavé).
    let source = media("camera-1080p-h264-aac.mp4");
    let dest = std::env::temp_dir().join("editor-media-proxy-mjpeg-range.mov");
    let _ = std::fs::remove_file(&dest);
    editor_media::generate_proxy(&source, &dest, 360, ProxyCodec::Mjpeg, &mut |_| {}, &|| {
        false
    })
    .unwrap();
    let first_frame = |path: &std::path::Path| {
        VideoDecoder::open(path, DecoderOptions::default())
            .unwrap()
            .next_frame()
            .unwrap()
            .unwrap()
    };
    let proxied = first_frame(&dest);
    let original = first_frame(&source);
    let _ = std::fs::remove_file(&dest);
    assert!(!proxied.color.full_range, "plans NV12 en plage limitée");
    let mean = |y: &[u8]| y.iter().map(|&v| f64::from(v)).sum::<f64>() / y.len() as f64;
    let (proxy_luma, source_luma) = (mean(&proxied.y), mean(&original.y));
    assert!(
        (proxy_luma - source_luma).abs() < 2.0,
        "luminance moyenne : proxy {proxy_luma:.1} / source {source_luma:.1}"
    );
}

#[test]
fn a_prores_proxy_keeps_every_frame_in_limited_range() {
    let source = media("camera-1080p-h264-aac.mp4");
    let dest = std::env::temp_dir().join("editor-media-proxy-prores-test.mov");
    let _ = std::fs::remove_file(&dest);
    editor_media::generate_proxy(
        &source,
        &dest,
        360,
        ProxyCodec::ProRes,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let original = probe(&source).unwrap();
    let proxy = probe(&dest).unwrap();
    let video = proxy.video.clone().unwrap();
    assert_eq!(video.codec, "prores");
    assert_eq!((video.width, video.height), (640, 360));
    // Durée des paquets posée à une image : la dernière image n'est pas perdue.
    let gap = (ms(proxy.duration) - ms(original.duration)).abs();
    assert!(
        gap < 1000.0 / 30.0,
        "durées : proxy {:?} / source {:?}",
        proxy.duration,
        original.duration
    );

    let mut decoder = VideoDecoder::open(&dest, DecoderOptions::default()).unwrap();
    let mut frames = 0;
    let mut first = None;
    while let Some(frame) = decoder.next_frame().unwrap() {
        first.get_or_insert(frame.color.full_range);
        frames += 1;
        if cfg!(target_os = "macos") {
            assert!(decoder.decoded_on_gpu(), "ProRes décodé par VideoToolbox");
        }
    }
    assert_eq!(frames, 3 * 30, "3 s à 30 i/s");
    assert_eq!(first, Some(false), "plage limitée lue dans le proxy");
}

#[test]
fn a_sine_at_one_eighth_scale_measures_about_minus_21_lufs_and_minus_18_dbtp() {
    // Sinus 440 Hz de test-music.mp3, généré par la source `sine` de FFmpeg à 1/8 de la
    // pleine échelle (-18 dBFS) : ~ -3 - 18 = -21 LUFS et ~ -18 dBTP.
    let path = media("sine-440.mp3");
    let analysis = editor_media::analyze_audio(&path, 0, &mut |_| {}, &|| false).unwrap();
    let lufs = analysis.loudness.integrated_lufs.unwrap();
    let peak = analysis.loudness.true_peak_dbtp.unwrap();
    assert!((-23.0..=-19.0).contains(&lufs), "{lufs} LUFS");
    assert!((-19.0..=-17.0).contains(&peak), "{peak} dBTP");
    // 3 s en tranches de 10 ms : ~300 couples (min, max).
    let buckets = analysis.waveform.peaks.len() / 2;
    assert!((295..=305).contains(&buckets), "{buckets} tranches");
}

#[test]
fn the_sync_clip_waveform_shows_one_beep_per_second() {
    let path = media("sync-flash-beep.mp4");
    let analysis = editor_media::analyze_audio(&path, 0, &mut |_| {}, &|| false).unwrap();
    let loud: Vec<bool> = analysis
        .waveform
        .peaks
        .as_chunks::<2>()
        .0
        .iter()
        // Bip à 1/8 de la pleine échelle (pic ~16 sur 127), silence à 0 entre les bips.
        .map(|[_, max]| *max > 8)
        .collect();
    // Front montant du son = début d'un bip : un par seconde sur 6 s.
    let beeps = loud.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(loud[0]);
    assert!((5..=7).contains(&beeps), "{beeps} bips");
}

/// Seek audio sur un fichier dont la vidéo n'a qu'une image clé au début : le décodage doit
/// reprendre près de l'instant visé, pas au début du fichier (bug trouvé au M4).
#[test]
fn an_audio_seek_lands_near_the_target_even_with_sparse_video_keyframes() {
    let path = media("sync-flash-beep.mp4");
    let mut decoder = editor_media::AudioDecoder::open(&path, 0, 48_000, 2).unwrap();
    let target = Flicks(Flicks::from_seconds(1).0 / 2);
    decoder.seek(target).unwrap();
    let chunk = decoder.next_chunk().unwrap().unwrap();
    let gap = (target - chunk.pts).as_seconds_f64();
    assert!(
        (0.0..0.1).contains(&gap),
        "le décodage reprend {gap} s avant l'instant visé"
    );
}

#[test]
fn an_mp3_with_cover_art_is_imported_as_audio() {
    let path = media("music-cover.mp3");
    let info = probe(&path).unwrap();
    assert!(info.video.is_none(), "la pochette n'est pas un flux vidéo");
    assert_eq!(info.audio_stream_count, 1);
    assert_eq!(
        info.to_media_info().kind,
        editor_core::model::MediaKind::Audio
    );
}

// Caméscope AVCHD (.MTS) : MPEG-TS, H.264 entrelacé, AC-3, flux qui commence à 3 601 s.
#[test]
fn an_avchd_clip_starts_at_zero_and_seeks_to_the_requested_time() {
    let path = media("avchd-interlaced.mts");
    let info = probe(&path).unwrap();
    assert!(
        (ms(info.duration) - 4_000.0).abs() < 100.0,
        "durée {} ms",
        ms(info.duration)
    );
    let mut decoder = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let first = decoder.next_frame().unwrap().unwrap();
    // Exactement à 0 : sinon aucune image ne couvre le début du clip (viewer noir).
    assert!(
        ms(first.pts).abs() < 0.5,
        "première image à {} ms",
        ms(first.pts)
    );
    for target in [3_000.0, 2_340.0, 1_000.0] {
        let time =
            Flicks::from_time_base(target as i64, editor_core::Rational::new_unchecked(1, 1000));
        let frame = decoder.seek(time).unwrap().unwrap();
        let delta = target - ms(frame.pts);
        assert!(
            (0.0..40.5).contains(&delta),
            "seek {target} ms → {} ms",
            ms(frame.pts)
        );
    }
}

#[test]
fn an_avchd_clip_has_its_audio_aligned_on_its_video() {
    let path = media("avchd-interlaced.mts");
    let mut decoder = AudioDecoder::open(&path, 0, 48_000, 2).unwrap();
    let first = decoder.next_chunk().unwrap().unwrap();
    // Le son commence 5 ms avant l'image dans le fichier : ce décalage réel est gardé.
    assert!(
        (-6.0..-4.0).contains(&ms(first.pts)),
        "premier son à {} ms",
        ms(first.pts)
    );
}

#[test]
fn an_interlaced_clip_is_deinterlaced_without_combing() {
    let path = media("avchd-interlaced.mts");
    let mut decoder = VideoDecoder::open(&path, DecoderOptions::default()).unwrap();
    let time = Flicks::from_time_base(2_000, editor_core::Rational::new_unchecked(1, 1000));
    let frame = decoder.seek(time).unwrap().unwrap();
    let width = frame.width as usize;
    let row = |r: usize| &frame.y[r * width..(r + 1) * width];
    let diff = |a: &[u8], b: &[u8]| -> u64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as i64 - *y as i64).unsigned_abs())
            .sum()
    };
    // Peigne : deux lignes voisines (trames différentes) s'écartent bien plus que deux lignes
    // de la même trame. Désentrelacée, l'image n'a plus cet écart.
    let (mut neighbours, mut same_field) = (0u64, 0u64);
    for r in (0..frame.height as usize - 2).step_by(2) {
        neighbours += diff(row(r), row(r + 1));
        same_field += diff(row(r), row(r + 2));
    }
    assert!(
        neighbours < same_field * 3 / 2,
        "peigne : voisines {neighbours}, même trame {same_field}"
    );
}

#[test]
fn seeking_the_audio_of_an_avchd_clip_lands_just_before_the_requested_time() {
    let path = media("avchd-interlaced.mts");
    let mut decoder = AudioDecoder::open(&path, 0, 48_000, 2).unwrap();
    for target in [3_000.0, 2_340.0, 1_000.0] {
        let time =
            Flicks::from_time_base(target as i64, editor_core::Rational::new_unchecked(1, 1000));
        decoder.seek(time).unwrap();
        let chunk = decoder.next_chunk().unwrap().unwrap();
        let delta = target - ms(chunk.pts);
        assert!(
            (0.0..1_000.0).contains(&delta),
            "seek {target} ms → {} ms",
            ms(chunk.pts)
        );
    }
}

/// Diagnostic : décode le début d'un fichier quelconque, vidéo (logiciel et matériel) puis son.
/// `BOBINE_DECODE_FILE=<fichier> cargo test -p editor-media --test real_media -- --ignored --nocapture decodes_a_given_file`
#[test]
#[ignore = "fichier donné par BOBINE_DECODE_FILE"]
fn decodes_a_given_file() {
    let path =
        std::path::PathBuf::from(std::env::var("BOBINE_DECODE_FILE").expect("BOBINE_DECODE_FILE"));
    for hardware in [true, false] {
        let options = DecoderOptions {
            hardware,
            ..DecoderOptions::default()
        };
        match VideoDecoder::open(&path, options) {
            Ok(mut d) => {
                let mut n = 0;
                let result = loop {
                    match d.next_frame() {
                        Ok(Some(_)) if n < 200 => n += 1,
                        Ok(_) => break Ok(n),
                        Err(e) => break Err(e),
                    }
                };
                println!("vidéo (matériel {hardware}) : {result:?}");
            }
            Err(e) => println!("vidéo (matériel {hardware}) : ouverture en échec {e}"),
        }
    }
    match AudioDecoder::open(&path, 0, 48_000, 2) {
        Ok(mut d) => {
            let mut samples = 0usize;
            let result = loop {
                match d.next_chunk() {
                    Ok(Some(c)) if samples < 48_000 * 10 => samples += c.samples.len() / 2,
                    Ok(_) => break Ok(samples),
                    Err(e) => break Err(e),
                }
            };
            println!("son : {result:?}");
        }
        Err(e) => println!("son : ouverture en échec {e}"),
    }
}
