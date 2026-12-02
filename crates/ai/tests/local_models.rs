//! Transcription et VAD sur l'interview de test (`bench/media/test-interview.wav`, générée
//! par `just media` : voix de synthèse, 8 silences de 0,8 à 2 s).
//!
//! Les modèles (≈ 150 Mo) sont téléchargés au premier lancement dans `.deps/models` : ces
//! tests sont donc ignorés par défaut. Les lancer avec :
//! `cargo test -p editor-ai --release --test local_models -- --ignored --nocapture`

#![allow(clippy::unwrap_used)] // code de test

use editor_ai::models::{ModelId, download};
use editor_ai::silences::{MediaSpeech, SilenceParams, Span, spans_to_remove};
use editor_ai::{dictation, transcript, vad};
use std::path::PathBuf;
use std::time::Instant;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn model(id: ModelId) -> PathBuf {
    let dir = root().join(".deps/models");
    let path = id.path(&dir);
    if !path.exists() {
        eprintln!(
            "téléchargement de {} ({} Mo)…",
            id.file_name(),
            id.size_bytes() / 1_000_000
        );
        download(id, &dir, &mut |_| {}, &|| false).unwrap();
    }
    path
}

/// WAV PCM 16 bits mono 48 kHz → 16 kHz f32 (moyenne de 3 échantillons : assez pour la voix).
fn interview() -> Option<Vec<f32>> {
    let bytes = std::fs::read(root().join("bench/media/test-interview.wav")).ok()?;
    let data = bytes.windows(4).position(|w| w == b"data")? + 8;
    let samples: Vec<f32> = bytes[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    Some(
        samples
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| c.iter().sum::<f32>() / 3.0)
            .collect(),
    )
}

#[test]
#[ignore]
fn the_vad_finds_at_least_90_percent_of_the_long_silences() {
    let Some(samples) = interview() else {
        eprintln!("bench/media/test-interview.wav absent : lancer `just media`");
        return;
    };
    let started = Instant::now();
    let speech = vad::detect_speech(&model(ModelId::SileroVad), &samples).unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    let duration = samples.len() as f64 / 16_000.0;
    let media = MediaSpeech {
        duration,
        speech,
        words: None,
    };
    let cuts = spans_to_remove(&media, &SilenceParams::defaults("fr"));
    // Les 8 pauses de l'enregistrement font 0,8 à 2 s : chacune doit donner une coupe
    // (hors début et fin du fichier).
    let inner: Vec<&Span> = cuts
        .iter()
        .filter(|c| c.start > 0.0 && c.end < duration)
        .collect();
    eprintln!("VAD : {elapsed:.2} s pour {duration:.0} s d'audio ; coupes {inner:?}");
    assert!(
        inner.len() >= 8 * 9 / 10,
        "{} silences trouvés sur 8",
        inner.len()
    );
}

#[test]
#[ignore]
fn the_transcript_has_french_words_with_timestamps() {
    let Some(samples) = interview() else {
        return;
    };
    // Une closure qui capture, comme dans l'app (bug d'interruption de whisper-rs).
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let started = Instant::now();
    let result = transcript::transcribe(
        &model(ModelId::WhisperBase),
        &samples,
        None,
        |_| {},
        move || cancel.load(std::sync::atomic::Ordering::SeqCst),
    )
    .unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    let words = result.words();
    let text: String = words
        .iter()
        .map(|w| w.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    eprintln!(
        "transcription : {elapsed:.1} s, langue {}, {} mots",
        result.language,
        words.len()
    );
    eprintln!("{text}");
    assert_eq!(result.language, "fr");
    assert!(text.contains("bonjour"));
    assert!(text.contains("montage"));
    // Horodatage au mot : croissant, dans la durée du fichier.
    assert!(words.windows(2).all(|w| w[0].start <= w[1].start + 0.01));
    assert!(
        words
            .iter()
            .all(|w| w.end <= samples.len() as f64 / 16_000.0 + 0.5)
    );
}

/// De bout en bout : la VAD sur l'interview, le plan, et la transaction acceptée par le core.
/// Le calcul du plan (analyse déjà faite) doit prendre moins de 2 s pour 5 min de média.
#[test]
#[ignore]
fn the_silence_plan_is_a_valid_transaction_and_is_fast() {
    use editor_ai::silences::{CutMode, plan};
    use editor_core::command::{AddClip, ImportMedia, ImportedAsset, SetMediaInfo};
    use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
    use editor_core::model::{MediaInfo, MediaKind, Project};
    use editor_core::{Command, Editor, Flicks, Origin, Rational, Transaction};

    let Some(samples) = interview() else {
        return;
    };
    let duration = samples.len() as f64 / 16_000.0;
    let speech = vad::detect_speech(&model(ModelId::SileroVad), &samples).unwrap();
    // Le même enregistrement répété 7 fois : environ 5 min de parole.
    let repeated: Vec<Span> = (0..7)
        .flat_map(|i| {
            speech
                .iter()
                .map(move |s| Span::new(s.start + i as f64 * duration, s.end + i as f64 * duration))
        })
        .collect();
    let total = duration * 7.0;
    let media = MediaSpeech {
        duration: total,
        speech: repeated,
        words: None,
    };

    let tx = |commands| Transaction {
        label: "test".into(),
        origin: Origin::Ai,
        commands,
    };
    let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
    let length = Flicks((total * 705_600_000.0) as i64);
    editor
        .dispatch(&tx(vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId::new("m"),
                    path: "/i.wav".into(),
                    fingerprint: "f".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new("m"),
                info: MediaInfo {
                    kind: MediaKind::Audio,
                    duration: length,
                    width: 0,
                    height: 0,
                    fps: Rational::new_unchecked(30, 1),
                    audio_streams: 1,
                },
            }),
            Command::AddClip(AddClip {
                id: ClipId::new("c"),
                media: MediaId::new("m"),
                track: TrackId::new("s.a1"),
                at: Flicks::ZERO,
                source_in: None,
                duration: None,
                mode: None,
            }),
        ]))
        .unwrap();

    let started = Instant::now();
    let sequence = editor.project().active().unwrap().clone();
    let params = SilenceParams::defaults("fr");
    let spans = spans_to_remove(&media, &params);
    let result = plan(
        &sequence,
        &[ClipId::new("c")],
        &|_| spans.clone(),
        CutMode::Ripple,
        "sil",
    );
    let elapsed = started.elapsed().as_secs_f64();
    eprintln!(
        "plan : {elapsed:.3} s pour {:.0} s de média ; {} coupes, −{:.1} s",
        total,
        result.cuts.len(),
        result.removed_seconds
    );
    assert!(elapsed < 2.0);

    let before = editor.project().active().unwrap().duration();
    editor.dispatch(&tx(result.commands)).unwrap();
    let after = editor.project().active().unwrap().duration();
    let removed = (before - after).as_seconds_f64();
    assert!(
        (removed - result.removed_seconds).abs() < 0.05,
        "retiré {removed} s, annoncé {}",
        result.removed_seconds
    );
}

/// Critère de V2 (knowledge/12) : relâchement de la touche → texte affiché < 1,5 s pour une
/// phrase de 5 s. Le modèle est chargé au début de l'écoute (pendant que l'on parle) : au
/// relâchement, il ne reste que la transcription, mesurée ici sur 5 s de l'interview de test
/// (voix de synthèse). Modèle `base` (le plus petit retenu, knowledge/12).
#[test]
#[ignore]
fn dictation_of_a_five_second_sentence_is_ready_in_under_1_5_s() {
    let Some(samples) = interview() else {
        eprintln!("bench/media/test-interview.wav absent : lancer `just media`");
        return;
    };
    let loading = Instant::now();
    let model = dictation::Dictation::load(&model(ModelId::WhisperBase)).unwrap();
    let load = loading.elapsed().as_secs_f64();
    // 5 s de parole, à partir de 1 s (le début du fichier est un silence).
    let phrase = &samples[16_000..16_000 * 6];
    let mut best = f64::MAX;
    let mut text = String::new();
    // Trois essais : le premier paie l'initialisation des caches du processeur.
    for _ in 0..3 {
        let started = Instant::now();
        text = model.transcribe(phrase, Some("fr")).unwrap();
        best = best.min(started.elapsed().as_secs_f64());
    }
    eprintln!(
        "dictée : chargement {load:.2} s (pendant l'écoute), relâchement → texte {best:.2} s : {text:?}"
    );
    assert!(!text.is_empty());
    assert!(best < 1.5, "{best:.2} s");
}

#[test]
#[ignore]
fn the_automatic_language_mode_still_transcribes_the_interview_in_french() {
    let Some(samples) = interview() else {
        eprintln!("bench/media/test-interview.wav absent : lancer `just media`");
        return;
    };
    let started = Instant::now();
    let result = transcript::transcribe(
        &model(ModelId::WhisperBase),
        &samples,
        None,
        |_| {},
        || false,
    )
    .unwrap();
    eprintln!(
        "{} mots, langue {} en {:.1} s",
        result.words().len(),
        result.language,
        started.elapsed().as_secs_f64()
    );
    assert_eq!(result.language, "fr");
    assert!(result.words().len() > 20);
}

/// Part de la durée des mots qui tombe dans de la parole (selon la VAD) : 1 = aucun mot
/// n'empiète sur un silence. Mesure la justesse du timing des sous-titres.
fn words_in_speech(words: &[transcript::Word], speech: &[Span]) -> f64 {
    let (mut inside, mut total) = (0.0, 0.0);
    for w in words {
        total += w.end - w.start;
        for s in speech {
            inside += (w.end.min(s.end) - w.start.max(s.start)).max(0.0);
        }
    }
    inside / total.max(1e-9)
}

#[test]
#[ignore]
fn word_timings_stay_inside_speech() {
    let Some(samples) = interview() else {
        eprintln!("bench/media/test-interview.wav absent : lancer `just media`");
        return;
    };
    let speech = vad::detect_speech(&model(ModelId::SileroVad), &samples).unwrap();
    let mut result = transcript::transcribe(
        &model(ModelId::WhisperBase),
        &samples,
        Some("fr"),
        |_| {},
        || false,
    )
    .unwrap();
    let whisper = words_in_speech(&result.words(), &speech);
    // Comme dans l'app : mots recalés sur la parole.
    transcript::align_to_speech(&mut result, &speech);
    let aligned = words_in_speech(&result.words(), &speech);
    eprintln!(
        "TIMING mots dans la parole : Whisper + DTW {:.1} %, recalés {:.1} % ({} mots)",
        whisper * 100.0,
        aligned * 100.0,
        result.words().len()
    );
    assert!(aligned > 0.95, "{aligned}");
}

/// PE-0 (perception-v1 §1) : transcrit un média du jeu d'essai pour écrire ses questions.
/// Entrée : PCM brut 16 kHz mono s16le (`ffmpeg -i <média> -ac 1 -ar 16000 -f s16le <fichier>`),
/// sortie : JSON du transcript à côté (`<fichier>.json`).
/// `BOBINE_TRANSCRIBE=<fichier.pcm> cargo test --release -p editor-ai --test local_models -- --ignored --nocapture transcribe_a_bench_media`
#[test]
#[ignore]
fn transcribe_a_bench_media() {
    let input = PathBuf::from(std::env::var("BOBINE_TRANSCRIBE").expect("BOBINE_TRANSCRIBE"));
    let bytes = std::fs::read(&input).unwrap();
    let samples: Vec<f32> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    let started = Instant::now();
    // `BOBINE_TRANSCRIBE_LANG` : langue du média (fr par défaut).
    let language = std::env::var("BOBINE_TRANSCRIBE_LANG").unwrap_or("fr".into());
    let mut text = transcript::transcribe(
        &model(ModelId::WhisperLargeTurbo),
        &samples,
        Some(language.as_str()),
        |_| {},
        || false,
    )
    .unwrap();
    // Comme l'app (`ai_tasks::transcribe_media`) : mots recalés sur la parole de la VAD.
    let speech = vad::detect_speech(&model(ModelId::SileroVad), &samples).unwrap();
    transcript::align_to_speech(&mut text, &speech);
    let output = input.with_extension("json");
    std::fs::write(&output, serde_json::to_string(&text).unwrap()).unwrap();
    println!(
        "{} segments en {:.0} s → {}",
        text.segments.len(),
        started.elapsed().as_secs_f64(),
        output.display()
    );
}

/// Prises répétées et faux départs d'un transcript du banc (`BOBINE_TAKES=<fichier.json>`) : ce
/// qui part et la durée gardée.
#[test]
#[ignore = "transcript donné par BOBINE_TAKES"]
fn takes_of_a_bench_transcript() {
    let path = PathBuf::from(std::env::var("BOBINE_TAKES").expect("BOBINE_TAKES"));
    let t: transcript::Transcript =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let words = t.words();
    let found =
        editor_ai::retakes::find_all(&words, &editor_ai::silences::default_hesitations("fr"));
    let removed: f64 = found.iter().map(|r| r.removed.end - r.removed.start).sum();
    let total = words.last().map_or(0.0, |w| w.end);
    for r in &found {
        println!(
            "{:7.1}-{:7.1} retiré « {} »",
            r.removed.start,
            r.removed.end,
            r.removed_text.chars().take(90).collect::<String>()
        );
    }
    println!(
        "{} passages, {removed:.0} s retirées sur {total:.0} s",
        found.len()
    );
}

/// Recalage d'un dossier gardé sur son transcript (`BOBINE_DOSSIER=<rush sans extension>`) :
/// lignes prouvées avant et après.
#[test]
#[ignore = "dossier et transcript du banc"]
fn relocate_a_bench_dossier() {
    let base = PathBuf::from(std::env::var("BOBINE_DOSSIER").expect("BOBINE_DOSSIER"));
    let mut d: editor_ai::dossier::Dossier = serde_json::from_str(
        &std::fs::read_to_string(base.with_extension("dossier-v1.json")).unwrap(),
    )
    .unwrap();
    let t: transcript::Transcript =
        serde_json::from_str(&std::fs::read_to_string(base.with_extension("json")).unwrap())
            .unwrap();
    let before = d.lines.iter().filter(|l| l.proven).count();
    editor_ai::dossier::relocate(&mut d, &t.words());
    let after = d.lines.iter().filter(|l| l.proven).count();
    println!(
        "{} lignes : {before} prouvées avant, {after} après",
        d.lines.len()
    );
}
