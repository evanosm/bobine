//! Réglages d'export et préréglages (knowledge/05). Fonctions PURES, testées ci-dessous :
//! résolution des valeurs « celle de la séquence », taille estimée, validation.
//!
//! Le format JSON d'un préréglage est celui de `ExportPreset` (sérialisé tel quel) : c'est le
//! format documenté et partageable (future marketplace). Il est versionné par `version`.

use editor_core::Rational;
use editor_core::model::Sequence;
use editor_media::{AudioCodec, Container, EncoderInfo, RateControl, VideoCodec};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Version du format de préréglage. À incrémenter à chaque changement incompatible.
pub const PRESET_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    /// Toute l'image, avec des bandes noires.
    Fit,
    /// Remplit l'image en recadrant (défaut quand les ratios diffèrent).
    Fill,
    /// Déforme l'image.
    Stretch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VideoSettings {
    pub codec: VideoCodec,
    /// Nom FFmpeg de l'encodeur, `None` = Auto (matériel d'abord).
    pub encoder: Option<String>,
    /// `None` = profil par défaut de l'encodeur.
    pub profile: Option<String>,
    /// `None` = résolution de la séquence.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub scale_mode: ScaleMode,
    /// `None` = cadence de la séquence.
    pub fps: Option<Rational>,
    /// Plafond de cadence (Shorts : 60), appliqué à la cadence de la séquence.
    pub max_fps: Option<u32>,
    pub rate_control: RateControl,
    /// Débit cible, en kb/s.
    pub bitrate_kbps: u32,
    /// Débit cible au-dessus de 30 i/s (YouTube : 12 Mb/s à 60 i/s), `None` = le même.
    pub bitrate_kbps_high_fps: Option<u32>,
    /// Débit maximum en VBR, `None` = 1,5 × la cible.
    pub max_bitrate_kbps: Option<u32>,
    /// Qualité constante, 0-51 (plus bas = meilleur). 23 par défaut.
    pub quality: u8,
    /// Intervalle entre images clés, en secondes.
    pub keyframe_seconds: f32,
    pub b_frames: u32,
    pub ten_bit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct LoudnessTarget {
    pub target_lufs: f32,
    /// Plafond true peak, −1 dBTP par défaut.
    pub true_peak_dbtp: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AudioSettings {
    pub codec: AudioCodec,
    pub sample_rate: u32,
    pub channels: u16,
    /// kb/s (AAC, MP3). Ignoré en PCM.
    pub bitrate_kbps: u32,
    /// `None` = pas de normalisation.
    pub loudness: Option<LoudnessTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportSettings {
    pub container: Container,
    /// `None` = audio seul.
    pub video: Option<VideoSettings>,
    pub audio: AudioSettings,
}

/// Un préréglage : un point de départ que l'utilisateur peut modifier puis enregistrer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportPreset {
    pub version: u32,
    /// Id stable (`builtin:youtube-1080p`, ou un id généré pour ceux de l'utilisateur).
    pub id: String,
    /// Nom affiché. Les préréglages fournis ont une clé de traduction (`name_key`).
    pub name: String,
    pub name_key: Option<String>,
    pub builtin: bool,
    pub settings: ExportSettings,
}

fn video(
    codec: VideoCodec,
    size: Option<(u32, u32)>,
    kbps: u32,
    kbps_60: Option<u32>,
) -> VideoSettings {
    VideoSettings {
        codec,
        encoder: None,
        profile: if codec == VideoCodec::H264 {
            Some("high".into())
        } else {
            None
        },
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        scale_mode: ScaleMode::Fill,
        fps: None,
        max_fps: None,
        rate_control: RateControl::Vbr,
        bitrate_kbps: kbps,
        bitrate_kbps_high_fps: kbps_60,
        max_bitrate_kbps: None,
        quality: 23,
        keyframe_seconds: 2.0,
        b_frames: 2,
        ten_bit: false,
    }
}

fn aac(kbps: u32) -> AudioSettings {
    AudioSettings {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps: kbps,
        loudness: Some(LoudnessTarget {
            target_lufs: -14.0,
            true_peak_dbtp: -1.0,
        }),
    }
}

fn builtin(id: &str, key: &str, name: &str, settings: ExportSettings) -> ExportPreset {
    ExportPreset {
        version: PRESET_VERSION,
        id: format!("builtin:{id}"),
        name: name.into(),
        name_key: Some(key.into()),
        builtin: true,
        settings,
    }
}

/// Préréglages v0 du brief (knowledge/05).
pub fn builtin_presets() -> Vec<ExportPreset> {
    let pcm = AudioSettings {
        codec: AudioCodec::Pcm,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps: 2304,
        loudness: None,
    };
    let mut shorts = video(VideoCodec::H264, Some((1080, 1920)), 12_000, None);
    shorts.max_fps = Some(60);
    let mut master = video(VideoCodec::Hevc, None, 80_000, None);
    master.rate_control = RateControl::Vbr;
    master.b_frames = 0;
    vec![
        builtin(
            "youtube-1080p",
            "export.presets.youtube1080",
            "YouTube 1080p",
            ExportSettings {
                container: Container::Mp4,
                video: Some(video(
                    VideoCodec::H264,
                    Some((1920, 1080)),
                    8_000,
                    Some(12_000),
                )),
                audio: aac(384),
            },
        ),
        builtin(
            "youtube-4k",
            "export.presets.youtube4k",
            "YouTube 4K",
            ExportSettings {
                container: Container::Mp4,
                video: Some(video(
                    VideoCodec::H264,
                    Some((3840, 2160)),
                    45_000,
                    Some(68_000),
                )),
                audio: aac(384),
            },
        ),
        builtin(
            "shorts",
            "export.presets.shorts",
            "Shorts / TikTok / Reels",
            ExportSettings {
                container: Container::Mp4,
                video: Some(shorts),
                audio: aac(256),
            },
        ),
        builtin(
            "portrait-4-5",
            "export.presets.portrait45",
            "Instagram 4:5",
            ExportSettings {
                container: Container::Mp4,
                video: Some(video(VideoCodec::H264, Some((1080, 1350)), 10_000, None)),
                audio: aac(256),
            },
        ),
        builtin(
            "square",
            "export.presets.square",
            "Carré 1:1",
            ExportSettings {
                container: Container::Mp4,
                video: Some(video(VideoCodec::H264, Some((1080, 1080)), 8_000, None)),
                audio: aac(256),
            },
        ),
        builtin(
            "light",
            "export.presets.light",
            "Léger (messagerie)",
            ExportSettings {
                container: Container::Mp4,
                video: Some(video(VideoCodec::H264, Some((1280, 720)), 2_500, None)),
                audio: aac(128),
            },
        ),
        builtin(
            "master",
            "export.presets.master",
            "Master",
            ExportSettings {
                container: Container::Mov,
                video: Some(master),
                audio: pcm.clone(),
            },
        ),
        builtin(
            "audio",
            "export.presets.audio",
            "Audio seul",
            ExportSettings {
                container: Container::Wav,
                video: None,
                audio: pcm,
            },
        ),
    ]
}

/// Chemin libre : `path` s'il n'existe pas et n'est pas dans `taken` (fichiers que d'autres
/// exports de la file vont écrire), sinon « nom (2).ext », « nom (3).ext »…
pub fn unique_path(path: &std::path::Path, taken: &[std::path::PathBuf]) -> std::path::PathBuf {
    let free = |p: &std::path::Path| !p.exists() && !taken.iter().any(|t| t == p);
    if free(path) {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("export");
    let ext = path.extension().and_then(|e| e.to_str());
    (2..)
        .map(|n| match ext {
            Some(ext) => path.with_file_name(format!("{stem} ({n}).{ext}")),
            None => path.with_file_name(format!("{stem} ({n})")),
        })
        .find(|candidate| free(candidate))
        .unwrap_or_else(|| path.to_path_buf())
}

/// Les valeurs réelles de l'export pour une séquence donnée.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct Resolved {
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    /// Débit vidéo retenu (kb/s), 0 en audio seul ou sans débit cible (qualité, ProRes).
    pub video_kbps: u32,
    pub audio_kbps: u32,
    /// Encodeur réellement utilisé (Auto résolu).
    pub encoder: Option<String>,
    /// Taille estimée en octets, `None` = variable (qualité constante, ProRes).
    pub estimated_bytes: Option<u64>,
    pub duration_seconds: f64,
}

/// Résout les « celle de la séquence », le plafond de cadence et l'encodeur Auto, et estime
/// la taille : (débit vidéo + débit audio) × durée (knowledge/05).
pub fn resolve(
    settings: &ExportSettings,
    sequence: &Sequence,
    duration_seconds: f64,
    encoders: &[EncoderInfo],
) -> Resolved {
    let audio_kbps = match settings.audio.codec {
        // PCM 24 bits : fréquence × canaux × 24 bits.
        AudioCodec::Pcm => {
            settings.audio.sample_rate * u32::from(settings.audio.channels) * 24 / 1000
        }
        _ => settings.audio.bitrate_kbps,
    };
    let Some(v) = settings
        .video
        .as_ref()
        .filter(|_| settings.container.has_video())
    else {
        return Resolved {
            width: 0,
            height: 0,
            fps: sequence.fps,
            video_kbps: 0,
            audio_kbps,
            encoder: None,
            estimated_bytes: Some(bytes(audio_kbps, duration_seconds)),
            duration_seconds,
        };
    };
    // Résolution paire : les encodeurs 4:2:0 l'exigent.
    let even = |x: u32| (x / 2 * 2).max(2);
    let width = even(v.width.unwrap_or(sequence.width));
    let height = even(v.height.unwrap_or(sequence.height));
    let mut fps = v.fps.unwrap_or(sequence.fps);
    if let Some(max) = v.max_fps
        && f64::from(fps.num) / f64::from(fps.den) > f64::from(max) + 0.01
    {
        fps = Rational::new_unchecked(max, 1);
    }
    let high_fps = f64::from(fps.num) / f64::from(fps.den) > 31.0;
    let video_kbps = match (v.rate_control, v.codec) {
        (_, VideoCodec::Prores) | (RateControl::Quality, _) => 0,
        _ if high_fps => v.bitrate_kbps_high_fps.unwrap_or(v.bitrate_kbps),
        _ => v.bitrate_kbps,
    };
    let variable = video_kbps == 0;
    Resolved {
        width,
        height,
        fps,
        video_kbps,
        audio_kbps,
        encoder: pick_encoder(v, encoders).map(|e| e.name.clone()),
        estimated_bytes: (!variable).then(|| bytes(video_kbps + audio_kbps, duration_seconds)),
        duration_seconds,
    }
}

fn bytes(kbps: u32, seconds: f64) -> u64 {
    (f64::from(kbps) * 1000.0 / 8.0 * seconds).round() as u64
}

/// L'encodeur choisi, ou le premier qui convient (le catalogue est trié matériel d'abord).
pub fn pick_encoder<'a>(
    video: &VideoSettings,
    encoders: &'a [EncoderInfo],
) -> Option<&'a EncoderInfo> {
    let fits = |e: &&EncoderInfo| e.codec == video.codec && (!video.ten_bit || e.ten_bit);
    match &video.encoder {
        Some(name) => encoders.iter().find(|e| &e.name == name),
        None => encoders.iter().find(fits),
    }
}

/// Un réglage impossible, avec la raison (code traduit par l'UI). Jamais ignoré en silence :
/// l'export refuse de partir tant qu'il en reste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SettingIssue {
    /// Champ concerné (`video.ten_bit`, `audio.codec`…).
    pub field: String,
    /// Code stable : `encoder_unavailable`, `unsupported_by_encoder`, `unsupported_by_container`…
    pub code: String,
}

pub fn issues(
    settings: &ExportSettings,
    sequence: &Sequence,
    encoders: &[EncoderInfo],
) -> Vec<SettingIssue> {
    let mut list = Vec::new();
    let mut add = |field: &str, code: &str| {
        list.push(SettingIssue {
            field: field.into(),
            code: code.into(),
        })
    };
    let audio = &settings.audio;
    match settings.container {
        Container::Mp4 if audio.codec == AudioCodec::Pcm => {
            add("audio.codec", "unsupported_by_container")
        }
        Container::Wav if audio.codec != AudioCodec::Pcm => {
            add("audio.codec", "unsupported_by_container")
        }
        Container::Mp3 if audio.codec != AudioCodec::Mp3 => {
            add("audio.codec", "unsupported_by_container")
        }
        _ => {}
    }
    if settings.container.has_video() {
        let Some(v) = &settings.video else {
            add("video", "container_needs_video");
            return list;
        };
        if v.codec == VideoCodec::Prores && settings.container != Container::Mov {
            add("container", "prores_needs_mov");
        }
        match pick_encoder(v, encoders) {
            None => add("video.encoder", "encoder_unavailable"),
            Some(e) => {
                if e.codec != v.codec {
                    add("video.encoder", "wrong_codec");
                }
                if v.ten_bit && !e.ten_bit {
                    add("video.ten_bit", "unsupported_by_encoder");
                }
                if v.b_frames > 0 && !e.b_frames {
                    add("video.b_frames", "unsupported_by_encoder");
                }
                if !e.rate_controls.is_empty() && !e.rate_controls.contains(&v.rate_control) {
                    add("video.rate_control", "unsupported_by_encoder");
                }
                if let Some(profile) = &v.profile
                    && !e.profiles.contains(profile)
                {
                    add("video.profile", "unsupported_by_encoder");
                }
            }
        }
        if v.width.is_some_and(|w| !(16..=8192).contains(&w))
            || v.height.is_some_and(|h| !(16..=8192).contains(&h))
        {
            add("video.size", "out_of_range");
        }
        // Un format vertical depuis un projet horizontal recadrerait l'image à la place de
        // l'utilisateur : refusé, il passe d'abord la composition en vertical.
        if let (Some(w), Some(h)) = (v.width, v.height)
            && h > w
            && sequence.width > sequence.height
        {
            add("video.size", "orientation_mismatch");
        }
        if v.fps.is_some_and(|f| {
            f.num == 0 || f.den == 0 || f64::from(f.num) / f64::from(f.den) > 240.0
        }) {
            add("video.fps", "out_of_range");
        }
    }
    if ![44_100, 48_000, 96_000].contains(&audio.sample_rate) {
        add("audio.sample_rate", "out_of_range");
    }
    if !(1..=2).contains(&audio.channels) {
        add("audio.channels", "out_of_range");
    }
    list
}

/// Nom de fichier à partir du modèle (`{projet}`, `{sequence}`, `{preset}`, `{date}`), sans
/// caractères interdits par Windows ou macOS.
pub fn file_name(
    template: &str,
    project: &str,
    sequence: &str,
    preset: &str,
    date: &str,
) -> String {
    let name = template
        .replace("{projet}", project)
        .replace("{project}", project)
        .replace("{sequence}", sequence)
        .replace("{preset}", preset)
        .replace("{date}", date);
    let cleaned: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_owned();
    if trimmed.is_empty() {
        "export".into()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ids::SequenceId;
    use imbl::Vector;

    fn sequence(width: u32, height: u32, fps: u32) -> Sequence {
        Sequence {
            id: SequenceId::new("s"),
            name: "S".into(),
            width,
            height,
            fps: Rational::new_unchecked(fps, 1),
            sample_rate: 48_000,
            auto_settings: false,
            tracks: Vector::new(),
            markers: Vec::new(),
            micro_fades: true,
        }
    }

    fn nvenc() -> Vec<EncoderInfo> {
        editor_media::known_encoders()
            .into_iter()
            .filter(|e| e.name.ends_with("_nvenc") || e.name == "prores_ks")
            .collect()
    }

    fn preset(id: &str) -> ExportSettings {
        builtin_presets()
            .into_iter()
            .find(|p| p.id == format!("builtin:{id}"))
            .map(|p| p.settings)
            .unwrap_or_else(|| panic!("préréglage {id}"))
    }

    #[test]
    fn youtube_1080p_downscales_a_4k_sequence_and_keeps_its_frame_rate() {
        let r = resolve(
            &preset("youtube-1080p"),
            &sequence(3840, 2160, 30),
            60.0,
            &nvenc(),
        );
        assert_eq!((r.width, r.height), (1920, 1080));
        assert_eq!(r.fps, Rational::new_unchecked(30, 1));
        assert_eq!(r.video_kbps, 8_000);
    }

    #[test]
    fn youtube_uses_the_higher_bitrate_at_60_fps() {
        let r = resolve(
            &preset("youtube-1080p"),
            &sequence(1920, 1080, 60),
            60.0,
            &nvenc(),
        );
        assert_eq!(r.video_kbps, 12_000);
    }

    #[test]
    fn shorts_are_vertical_and_capped_at_60_fps() {
        let r = resolve(
            &preset("shorts"),
            &sequence(1920, 1080, 120),
            10.0,
            &nvenc(),
        );
        assert_eq!((r.width, r.height), (1080, 1920));
        assert_eq!(r.fps, Rational::new_unchecked(60, 1));
    }

    #[test]
    fn the_estimated_size_is_bitrate_times_duration() {
        // (8 000 + 384) kb/s × 60 s / 8 = 62,88 Mo.
        let r = resolve(
            &preset("youtube-1080p"),
            &sequence(1920, 1080, 30),
            60.0,
            &nvenc(),
        );
        assert_eq!(r.estimated_bytes, Some(62_880_000));
    }

    #[test]
    fn constant_quality_has_no_size_estimate() {
        let mut settings = preset("youtube-1080p");
        if let Some(v) = settings.video.as_mut() {
            v.rate_control = RateControl::Quality;
        }
        let r = resolve(&settings, &sequence(1920, 1080, 30), 60.0, &nvenc());
        assert_eq!(r.estimated_bytes, None);
    }

    #[test]
    fn auto_picks_a_hardware_encoder_first() {
        let r = resolve(
            &preset("youtube-1080p"),
            &sequence(1920, 1080, 30),
            1.0,
            &nvenc(),
        );
        assert_eq!(r.encoder.as_deref(), Some("h264_nvenc"));
    }

    #[test]
    fn every_builtin_preset_is_valid_with_nvenc() {
        for p in builtin_presets() {
            // Une séquence au format du préréglage (ou 16:9 si le préréglage garde le sien).
            let (w, h) = p
                .settings
                .video
                .as_ref()
                .and_then(|v| v.width.zip(v.height))
                .unwrap_or((1920, 1080));
            assert_eq!(
                issues(&p.settings, &sequence(w, h, 30), &nvenc()),
                vec![],
                "{}",
                p.id
            );
        }
    }

    #[test]
    fn a_vertical_format_is_refused_on_a_horizontal_project_but_not_on_a_vertical_one() {
        let shorts = preset("shorts");
        let refused = issues(&shorts, &sequence(1920, 1080, 30), &nvenc());
        assert!(
            refused
                .iter()
                .any(|i| i.field == "video.size" && i.code == "orientation_mismatch")
        );
        assert_eq!(issues(&shorts, &sequence(1080, 1920, 30), &nvenc()), vec![]);
        // Un format horizontal depuis un projet vertical n'est pas concerné : le cadrage reste visible.
        let wide = preset("youtube-1080p");
        assert_eq!(issues(&wide, &sequence(1080, 1920, 30), &nvenc()), vec![]);
    }

    #[test]
    fn pcm_audio_is_refused_in_mp4() {
        let mut settings = preset("youtube-1080p");
        settings.audio.codec = AudioCodec::Pcm;
        assert_eq!(
            issues(&settings, &sequence(1920, 1080, 30), &nvenc())[0].field,
            "audio.codec"
        );
    }

    #[test]
    fn ten_bit_h264_is_refused_with_a_reason() {
        let mut settings = preset("youtube-1080p");
        if let Some(v) = settings.video.as_mut() {
            v.ten_bit = true;
            v.encoder = Some("h264_nvenc".into());
        }
        let found = issues(&settings, &sequence(1920, 1080, 30), &nvenc());
        assert!(
            found
                .iter()
                .any(|i| i.field == "video.ten_bit" && i.code == "unsupported_by_encoder")
        );
    }

    #[test]
    fn a_taken_export_path_gets_a_numbered_name() {
        let dir = std::env::temp_dir().join(format!("bobine-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let first = dir.join("film.mp4");
        assert_eq!(unique_path(&first, &[]), first);
        std::fs::write(&first, b"x").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(unique_path(&first, &[]), dir.join("film (2).mp4"));
        std::fs::write(dir.join("film (2).mp4"), b"x").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(unique_path(&first, &[]), dir.join("film (3).mp4"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn social_presets_have_the_expected_frame_sizes() {
        let size = |id: &str| {
            preset(id)
                .video
                .map(|v| (v.width.unwrap_or(0), v.height.unwrap_or(0)))
        };
        assert_eq!(size("square"), Some((1080, 1080)));
        assert_eq!(size("portrait-4-5"), Some((1080, 1350)));
        assert_eq!(size("light"), Some((1280, 720)));
    }
    #[test]
    fn a_preset_survives_a_json_round_trip() {
        for p in builtin_presets() {
            let json = serde_json::to_string(&p).unwrap_or_default();
            let back: ExportPreset = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(back, p);
        }
    }

    #[test]
    fn file_names_use_the_variables_and_drop_forbidden_characters() {
        assert_eq!(
            file_name(
                "{projet} - {preset} {date}",
                "Mon/projet",
                "S1",
                "YouTube 1080p",
                "2026-11-18"
            ),
            "Mon-projet - YouTube 1080p 2026-11-18"
        );
        assert_eq!(file_name("???", "", "", "", ""), "---");
        assert_eq!(file_name("  ", "", "", "", ""), "export");
    }
}
