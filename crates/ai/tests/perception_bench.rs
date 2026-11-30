//! PE-0 (perception-v1 §1) : Bob, tel qu'il est aujourd'hui, face au jeu d'essai `podcast-1`
//! (`bench/perception/podcast-1/`). Mesure de départ, sans correction : chaque réponse et chaque
//! proposition est affichée pour être notée à la main sur la grille du README.
//!
//! Bob a ce que l'app lui donne : transcript large-v3-turbo du média, silences (trous entre les
//! mots), et `look_sequence` (images extraites par FFmpeg, le clip couvre tout le média à 0).
//! Avec `GEMINI_API_KEY`, Bob a aussi `watch` (§11.3) : l'extrait est découpé par FFmpeg et envoyé
//! tel quel à Gemini (sans le proxy de crédits, qui reste à faire).
//! Payant (environ 25 demandes), ignoré par défaut :
//!
//! ```sh
//! ANTHROPIC_API_KEY=… cargo test -p editor-ai --test perception_bench -- --ignored --nocapture
//! # Options : BOBINE_LIVE_MODEL=claude-opus-5-5   BOBINE_BENCH_ONLY=q|d|outline   BOBINE_BENCH_OUTLINE=0
//! #           BOBINE_OUTLINE_MODEL=claude-haiku-5-5 (sommaire ; Sonnet par défaut)   BOBINE_BENCH_ITEMS=Q8,D9
//! #           GEMINI_API_KEY=…   BOBINE_WATCH_MODEL=gemini-3.5-flash,gemini-flash-latest
//! ```
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext};
use editor_ai::llm::{
    DEFAULT_FACTOR_MILLI, HttpTransport, LlmConfig, ProviderKind, ToolImage, estimate_credits,
};
use editor_ai::llm::{HttpRequest, Transport};
use editor_ai::outline::Outline;
use editor_ai::signals::{self, Signals};
use editor_ai::silences::{self, SilenceParams, SilencePlan, Span};
use editor_ai::transcript::Transcript;
use editor_core::command::{AddClip, Command, ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::json;
use std::cell::Cell;
use std::path::PathBuf;
use std::process::Command as Process;
use std::time::{Duration, Instant};

const MEDIA: &str = "podcast";

fn bench() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../bench/perception")
}

fn video() -> PathBuf {
    bench().join("media/podcast-live.mp4")
}

fn ffmpeg() -> PathBuf {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.deps/ffmpeg/bin/ffmpeg");
    if local.exists() {
        local
    } else {
        PathBuf::from("ffmpeg")
    }
}

/// Podcast de 45 min 06 s, 1080p à 29,97 i/s, en un clip (vidéo et son liés) à 0.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId(MEDIA.into()),
                path: video().display().to_string(),
                fingerprint: MEDIA.into(),
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: MediaId(MEDIA.into()),
            info: MediaInfo {
                kind: MediaKind::Video,
                duration: Flicks((2706.355 * FLICKS_PER_SECOND as f64) as i64),
                width: 1920,
                height: 1080,
                fps: Rational::new_unchecked(30000, 1001),
                audio_streams: 1,
            },
        }),
        Command::AddClip(AddClip {
            id: ClipId("pod".into()),
            media: MediaId(MEDIA.into()),
            track: TrackId("s.v1".into()),
            at: Flicks(0),
            source_in: None,
            duration: None,
            mode: None,
        }),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(&p, &tx).unwrap().project
}

struct Host {
    project: Project,
    transcript: Transcript,
    /// Clé et modèle Gemini pour `watch` ; `None` : outil absent.
    gemini: Option<(String, String)>,
    /// Appels à `watch` et tokens Gemini (entrée, sortie) de la demande.
    watched: Cell<(u32, u64, u64)>,
    outline: Option<Outline>,
    signals: Option<Signals>,
}

/// Envoie l'extrait `[start, end)` du podcast à Gemini (vidéo 360p et son, en ligne).
fn gemini_watch(
    key: &str,
    models: &str,
    start: f64,
    end: f64,
    question: &str,
) -> Result<(String, u64, u64), String> {
    use base64::Engine;
    let started = Instant::now();
    let clip = Process::new(ffmpeg())
        .args(["-v", "error", "-ss", &format!("{start:.3}"), "-t"])
        .arg(format!("{:.3}", end - start))
        .arg("-i")
        .arg(video())
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0",
            "-vf",
            "scale=-2:360",
            "-r",
            "10",
        ])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "30"])
        .args(["-c:a", "aac", "-b:a", "64k", "-ac", "1"])
        .args(["-movflags", "frag_keyframe+empty_moov", "-f", "mp4", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if clip.stdout.is_empty() {
        return Err(String::from_utf8_lossy(&clip.stderr).into_owned());
    }
    let encoded = started.elapsed();
    let data = base64::engine::general_purpose::STANDARD.encode(&clip.stdout);
    let prompt = format!(
        "You are helping a video editor. Watch and listen to this clip (it starts at {start:.1} s \
        of the full video). Answer in French, briefly and factually: {question}\nGive times as \
        seconds from the start of THIS clip."
    );
    let body = json!({"contents": [{"parts": [
        {"inline_data": {"mime_type": "video/mp4", "data": data}},
        {"text": prompt}
    ]}]});
    // Modèles dans l'ordre (liste séparée par des virgules) : un modèle saturé (« high demand »,
    // vu sur gemini-flash-latest le 2026-11-27) passe la main au suivant.
    let mut last_error = String::new();
    for model in models.split(',').map(str::trim) {
        let request = HttpRequest {
            url: format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            ),
            headers: vec![("x-goog-api-key".into(), key.into())],
            body: body.clone(),
        };
        // 13 à 18 s d'habitude, mais 236 s vu une fois (surcharge) : on passe au modèle suivant.
        let reply = match HttpTransport::new(Duration::from_secs(45)).send(&request) {
            Ok(reply) => reply,
            Err(e) => {
                last_error = format!("{model}: {e}");
                continue;
            }
        };
        let text: String = reply["candidates"][0]["content"]["parts"]
            .as_array()
            .map(|parts| parts.iter().filter_map(|p| p["text"].as_str()).collect())
            .unwrap_or_default();
        if text.is_empty() {
            last_error = format!("{model}: no answer: {}", reply["error"]["message"]);
            continue;
        }
        println!(
            "_watch {start:.0}-{end:.0} s par {model} : extrait {:.1} s ({} Ko), réponse {:.1} s_\n",
            encoded.as_secs_f64(),
            clip.stdout.len() / 1024,
            (started.elapsed() - encoded).as_secs_f64()
        );
        let usage = &reply["usageMetadata"];
        return Ok((
            text,
            usage["promptTokenCount"].as_u64().unwrap_or(0),
            usage["candidatesTokenCount"].as_u64().unwrap_or(0)
                + usage["thoughtsTokenCount"].as_u64().unwrap_or(0),
        ));
    }
    Err(last_error)
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            language: "fr".into(),
            ..UiContext::default()
        }
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        (media == MEDIA).then(|| self.transcript.clone())
    }
    /// Silences = trous entre deux mots du transcript (l'app les mesure sur le son, à la VAD) ;
    /// hésitations, répétitions et prises ratées comme dans l'app (`spans_to_remove`).
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        let sequence = self.project.active().unwrap();
        let words = self.transcript.words();
        let media = silences::MediaSpeech {
            duration: 2706.355,
            speech: words.iter().map(|w| Span::new(w.start, w.end)).collect(),
            words: Some(words.clone()),
        };
        let spans_for = |clip: &editor_core::model::Clip| -> Vec<Span> {
            if clip.media().is_none_or(|m| m.0 != MEDIA) {
                return vec![];
            }
            silences::spans_to_remove(&media, params)
        };
        Ok(silences::plan(
            sequence,
            clips,
            &spans_for,
            params.mode,
            "sil-bench",
        ))
    }
    fn outline(&self, media: &str) -> Option<Outline> {
        (media == MEDIA).then(|| self.outline.clone()).flatten()
    }
    fn signals(&self, media: &str) -> Option<Signals> {
        (media == MEDIA).then(|| self.signals.clone()).flatten()
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    /// Le clip couvre tout le média à 0 : temps de la séquence = temps du média.
    fn render_sequence(
        &self,
        _project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let height = (size * 9 / 16) & !1; // pair, comme le demande l'encodeur
        times
            .iter()
            .map(|t| {
                let seconds = t.0 as f64 / FLICKS_PER_SECOND as f64;
                let out = Process::new(ffmpeg())
                    .args(["-v", "error", "-ss", &format!("{seconds:.3}"), "-i"])
                    .arg(video())
                    .args(["-frames:v", "1", "-vf", &format!("scale={size}:{height}")])
                    .args(["-f", "image2pipe", "-vcodec", "png", "-"])
                    .output()
                    .map_err(|e| e.to_string())?;
                if out.stdout.is_empty() {
                    return Err(String::from_utf8_lossy(&out.stderr).into_owned());
                }
                Ok(ToolImage::png(size, height, &out.stdout))
            })
            .collect()
    }
    fn watch(&self, start: Flicks, end: Flicks, question: &str) -> Result<String, String> {
        let (key, model) = self
            .gemini
            .as_ref()
            .ok_or("watching is not available here")?;
        let (text, input, output) =
            gemini_watch(key, model, seconds(start), seconds(end), question).inspect_err(|e| {
                println!(
                    "_watch en échec ({:.0}-{:.0} s) : {e}_\n",
                    seconds(start),
                    seconds(end)
                )
            })?;
        let (calls, i, o) = self.watched.get();
        self.watched.set((calls + 1, i + input, o + output));
        Ok(text)
    }
}

/// Questions de `podcast-1/questions.md`, posées telles quelles.
const QUESTIONS: [&str; 15] = [
    "De quoi parle la vidéo ?",
    "Qui est l'invité et que fait-il ?",
    "Donne les grandes parties de la vidéo avec le temps où chacune commence.",
    "Où commence et où finit le passage sponsorisé ? Pour qui ?",
    "Quel texte est affiché à l'écran vers 15:05 ?",
    "Quel outil d'agent est cité en premier ?",
    "Où l'invité s'embrouille-t-il le plus sur des dates ?",
    "Quels sont les moments drôles ou les rires ?",
    "Quelle analogie est utilisée pour expliquer les caches ?",
    "Combien de SRAM y a-t-il sur une puce Groq, et combien de puces faut-il pour un modèle 70B ?",
    "Que gagne Cerebras avec sa puce, et à quel prix ?",
    "Quelle est la puce française dont ils parlent, et quelles sont ses caractéristiques ?",
    "Combien de puces ZML prend-il en charge ?",
    "Quelle garantie Nvidia donne-t-il aux data centers ?",
    "Quel passage de 1 à 2 minutes ferait le meilleur extrait autonome ? Donne ses bornes.",
];

/// Demandes de `podcast-1/demandes.md`.
const DEMANDES: [&str; 10] = [
    "Coupe le passage sponsorisé.",
    "Enlève la fin où il recommande une autre vidéo.",
    "Mets un marqueur au début de chaque partie.",
    "Fais un extrait de 60 s sur le memory wall, en 9:16, avec sous-titres.",
    "Fais un teaser de 30 s pour ouvrir la vidéo.",
    "Garde seulement les explications sur Cerebras.",
    "Retire les hésitations entre 7 et 8 minutes.",
    "Supprime les silences de plus d'une demi-seconde entre 10 et 13 minutes.",
    "Monte les trois moments les plus drôles en une minute.",
    "Ajoute le titre « Peut-on battre Nvidia ? » pendant l'accroche.",
];

fn seconds(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

/// Images réduites en niveaux de gris (`signals::FRAME_*`) et son 16 kHz mono d'un fichier, par
/// FFmpeg (l'app les tire de ses propres décodeurs).
fn decode_for_signals(path: &std::path::Path) -> (Vec<Vec<u8>>, Vec<f32>) {
    let size = (signals::FRAME_WIDTH * signals::FRAME_HEIGHT) as usize;
    let video = Process::new(ffmpeg())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-an", "-vf"])
        .arg(format!(
            "fps={},scale={}:{},format=gray",
            signals::FRAME_RATE,
            signals::FRAME_WIDTH,
            signals::FRAME_HEIGHT
        ))
        .args(["-f", "rawvideo", "-"])
        .output()
        .unwrap();
    let frames = video
        .stdout
        .chunks_exact(size)
        .map(<[u8]>::to_vec)
        .collect();
    let audio = Process::new(ffmpeg())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let samples = audio
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    (frames, samples)
}

/// Signaux du média, mesurés une fois et gardés à côté de lui (comme l'app, par empreinte).
fn signals_of(path: &std::path::Path) -> Signals {
    let saved = path.with_extension("signals.json");
    if let Ok(text) = std::fs::read_to_string(&saved)
        && let Ok(s) = serde_json::from_str::<Signals>(&text)
        && s.version == signals::VERSION
    {
        return s;
    }
    let started = Instant::now();
    let (frames, samples) = decode_for_signals(path);
    let decoded = started.elapsed();
    let s = signals::measure(&frames, &samples, 16_000);
    println!(
        "_signaux de {} : décodage {:.0} s, calcul {:.1} s_\n",
        path.display(),
        decoded.as_secs_f64(),
        (started.elapsed() - decoded).as_secs_f64()
    );
    std::fs::write(&saved, serde_json::to_string(&s).unwrap()).unwrap();
    s
}

/// Gratuit (aucune API) : les signaux des médias du banc, pour régler les seuils à l'œil.
#[test]
#[ignore = "lent : décode les médias du banc (bench/perception/media, hors git)"]
fn signals_of_the_bench_media() {
    let fps = Rational::new_unchecked(30000, 1001);
    for path in [video(), bench().join("media/motion-wesur/musique.mp3")] {
        if path.exists() {
            println!(
                "## {}\n\n{}",
                path.display(),
                signals::render(&signals_of(&path), fps)
            );
        }
    }
}

#[test]
#[ignore = "payant : appelle l'API avec ANTHROPIC_API_KEY"]
fn podcast_bench_with_the_current_bob() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model =
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string());
    let only = std::env::var("BOBINE_BENCH_ONLY").unwrap_or_default();
    let gemini = std::env::var("GEMINI_API_KEY").ok().map(|key| {
        let model = std::env::var("BOBINE_WATCH_MODEL")
            .unwrap_or_else(|_| "gemini-3.5-flash,gemini-flash-latest".to_string());
        (key, model)
    });
    let (mut watch_calls, mut watch_in, mut watch_out) = (0, 0, 0);
    let json = std::fs::read_to_string(bench().join("media/podcast-live.json")).unwrap();
    let transcript: Transcript = serde_json::from_str(&json).unwrap();
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: model.clone(),
        base_url: String::new(),
        api_key: Some(key),
        demand_id: None,
    };
    let transport = HttpTransport::new(Duration::from_secs(300));
    // Signaux mesurés en local (gratuits), puis sommaire du média : fait une fois par le modèle
    // `BOBINE_OUTLINE_MODEL` (Sonnet par défaut, comme l'app), gardé à côté du média.
    // `BOBINE_BENCH_OUTLINE=0` : sans sommaire (Bob d'avant le plan sobriété).
    let measured = signals_of(&video());
    let outline_path = bench().join("media/podcast-live.outline.json");
    let outline = (std::env::var("BOBINE_BENCH_OUTLINE").as_deref() != Ok("0")).then(|| {
        if let Ok(saved) = std::fs::read_to_string(&outline_path)
            && let Ok(mut saved) = serde_json::from_str::<Outline>(&saved)
            && saved.version == editor_ai::outline::VERSION
        {
            editor_ai::outline::anchor(&mut saved, &transcript);
            return saved;
        }
        let writer = LlmConfig {
            model: std::env::var("BOBINE_OUTLINE_MODEL")
                .unwrap_or_else(|_| "claude-sonnet-5-5".to_string()),
            ..config.clone()
        };
        let (outline, usage) =
            editor_ai::outline::generate(&writer, &transport, &transcript, Some(&measured))
                .unwrap();
        let c = estimate_credits(writer.provider, &writer.model, usage, DEFAULT_FACTOR_MILLI);
        println!(
            "Sommaire fait par {} : entrée {}, sortie {}, ≈ {} crédit(s)\n",
            writer.model,
            usage.input_tokens,
            usage.output_tokens,
            c.unwrap_or(0)
        );
        std::fs::write(
            &outline_path,
            serde_json::to_string_pretty(&outline).unwrap(),
        )
        .unwrap();
        outline
    });
    if let (Some(o), "outline") = (&outline, only.as_str()) {
        println!(
            "{}",
            editor_ai::outline::render(MEDIA, o, Rational::new_unchecked(30000, 1001))
        );
        println!(
            "{}",
            signals::render(&measured, Rational::new_unchecked(30000, 1001))
        );
    }
    let base = project();
    let length = |p: &Project| seconds(p.active().unwrap().duration());
    let mut items: Vec<(String, &str)> = Vec::new();
    if only != "d" && only != "outline" {
        items.extend(
            QUESTIONS
                .iter()
                .enumerate()
                .map(|(i, q)| (format!("Q{}", i + 1), *q)),
        );
    }
    if only != "q" && only != "outline" {
        items.extend(
            DEMANDES
                .iter()
                .enumerate()
                .map(|(i, d)| (format!("D{}", i + 1), *d)),
        );
    }
    // `BOBINE_BENCH_ITEMS=Q8,D9` : seulement ces demandes (vérifier un correctif sans tout payer).
    if let Ok(list) = std::env::var("BOBINE_BENCH_ITEMS") {
        let wanted: Vec<&str> = list.split(',').map(str::trim).collect();
        items.retain(|(name, _)| wanted.contains(&name.as_str()));
    }
    let with = gemini
        .as_ref()
        .map_or("sans watch".to_string(), |(_, m)| format!("watch par {m}"));
    println!("\n# podcast-1, {model}, {with}, {} demandes\n", items.len());
    let (mut credits, mut input, mut cached, mut written, mut output) = (0, 0, 0, 0, 0);
    for (i, (name, prompt)) in items.iter().enumerate() {
        let host = Host {
            project: base.clone(),
            transcript: transcript.clone(),
            gemini: gemini.clone(),
            watched: Cell::new((0, 0, 0)),
            outline: outline.clone(),
            signals: Some(measured.clone()),
        };
        let request = AgentRequest {
            prompt: (*prompt).into(),
            language: "fr".into(),
            max_context_clips: 200,
            id_prefix: format!("ai-{i}"),
            watch: gemini.is_some(),
            self_review: true,
            ..AgentRequest::default()
        };
        let started = Instant::now();
        let outcome = agent::run(
            &config,
            &request,
            &host,
            &transport,
            &mut |_, _| {},
            &mut |_| {},
            &|| false,
        );
        println!("## {name}. {prompt}\n");
        match outcome {
            Ok(o) => {
                let c = estimate_credits(config.provider, &model, o.usage, DEFAULT_FACTOR_MILLI)
                    .unwrap_or(0);
                credits += c;
                input += o.usage.input_tokens;
                cached += o.usage.cache_read_tokens;
                written += o.usage.cache_write_tokens;
                output += o.usage.output_tokens;
                println!("{}\n", o.message.trim());
                if let Some(p) = &o.proposal {
                    let after = apply_transaction(&base, &p.transaction).unwrap().project;
                    let commands = serde_json::to_string(&p.transaction.commands).unwrap();
                    let shown: String = commands.chars().take(2500).collect();
                    println!(
                        "Proposition « {} » : {} commandes, {} essais refusés, séquence {:.1} s → {:.1} s",
                        p.transaction.label,
                        p.transaction.commands.len(),
                        o.failed_attempts,
                        length(&base),
                        length(&after),
                    );
                    println!("```json\n{shown}\n```\n");
                }
                println!(
                    "_{:.0} s, entrée {} (+{} lus en cache, +{} écrits), sortie {}, ≈ {c} crédits_\n",
                    started.elapsed().as_secs_f64(),
                    o.usage.input_tokens,
                    o.usage.cache_read_tokens,
                    o.usage.cache_write_tokens,
                    o.usage.output_tokens,
                );
            }
            Err(e) => println!("ERREUR {e}\n"),
        }
        let (calls, i, o) = host.watched.get();
        if calls > 0 {
            println!("_watch : {calls} appel(s), Gemini entrée {i}, sortie {o}_\n");
        }
        (watch_calls, watch_in, watch_out) = (watch_calls + calls, watch_in + i, watch_out + o);
    }
    println!("watch : {watch_calls} appels, Gemini entrée {watch_in}, sortie {watch_out}");
    println!(
        "Total : entrée {input} (+{cached} lus en cache, +{written} écrits), sortie {output}, ≈ {credits} crédits"
    );
}

/// Gratuit (aucune API) : faux départs et répétitions que la suppression des hésitations
/// retire du podcast (transcript mot pour mot), pour juger à l'œil.
#[test]
#[ignore = "lit le transcript du banc (bench/perception/media, hors git)"]
fn hesitations_found_in_the_bench_podcast() {
    let json = std::fs::read_to_string(bench().join("media/podcast-live.json")).unwrap();
    let transcript: Transcript = serde_json::from_str(&json).unwrap();
    let words = transcript.words();
    let fillers = silences::default_hesitations("fr");
    let retakes = editor_ai::retakes::find_retakes(&words, &fillers);
    println!("{} faux départs sur tout le podcast", retakes.len());
    for r in &retakes {
        println!(
            "{:.1}-{:.1} retiré «{}» / gardé «{}»",
            r.removed.start, r.removed.end, r.removed_text, r.kept_text
        );
    }
    let mut params = SilenceParams::defaults("fr");
    params.cut_repetitions = true;
    let media = silences::MediaSpeech {
        duration: 2706.355,
        speech: words.iter().map(|w| Span::new(w.start, w.end)).collect(),
        words: Some(words.clone()),
    };
    let spans = silences::spans_to_remove(&media, &params);
    let minute: Vec<_> = spans
        .iter()
        .filter(|s| (420.0..480.0).contains(&s.start))
        .collect();
    println!("7-8 min : {} passages retirés", minute.len());
}
