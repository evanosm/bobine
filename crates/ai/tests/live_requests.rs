//! Les 10 demandes de test de knowledge/06 envoyées à un VRAI modèle (critère : 8 sur 10
//! produisent la bonne transaction au premier essai avec un modèle de pointe).
//!
//! Appelle l'API avec la clé de l'utilisateur, donc payant (environ 1 € pour les 10 demandes
//! avec Claude Opus 5.5) : ignoré par défaut. À lancer à la main :
//!
//! ```sh
//! ANTHROPIC_API_KEY=… cargo test -p editor-ai --test live_requests -- --ignored --nocapture
//! # Options : BOBINE_LIVE_MODEL=claude-sonnet-5-5   BOBINE_LIVE_LANG=en
//! ```
//!
//! Chaque transaction proposée est appliquée sur une copie du projet de test, puis le
//! résultat est vérifié (durée, volume, position…). Le score est affiché à la fin.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext};
use editor_ai::llm::{
    DEFAULT_FACTOR_MILLI, HttpTransport, LlmConfig, ProviderKind, estimate_credits,
};
use editor_ai::silences::{self, SilenceParams, SilencePlan, Span};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::{
    AddClip, AddTrack, Command, ImportMedia, ImportedAsset, SetClipEnabled, SetClipProp,
    SetMediaInfo,
};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{
    Clip, MediaInfo, MediaKind, Project, PropPath, PropValue, Sequence, TrackKind,
};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use std::time::Duration;

fn s(seconds: f64) -> Flicks {
    Flicks((seconds * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
}

fn info(kind: MediaKind, seconds: i64, width: u32, height: u32, audio: u32) -> MediaInfo {
    MediaInfo {
        kind,
        duration: Flicks::from_seconds(seconds),
        width,
        height,
        fps: Rational::new_unchecked(25, 1),
        audio_streams: audio,
    }
}

fn add(id: &str, media: &str, track: &str, at: f64, duration: Option<f64>) -> Command {
    Command::AddClip(AddClip {
        id: ClipId(id.into()),
        media: MediaId(media.into()),
        track: TrackId(track.into()),
        at: s(at),
        source_in: None,
        duration: duration.map(s),
        mode: None,
    })
}

/// Projet de test : interview de 5 min (V1 + A1), musique de 4 min (A2), un logo et des
/// plans de coupe à demi-opacité sur V2, dont deux désactivés.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let mut commands = vec![Command::ImportMedia(ImportMedia {
        assets: [
            ("itw-media", "D:/rush/interview.mp4"),
            ("music-media", "D:/sons/musique.mp3"),
            ("logo-media", "D:/gfx/logo.png"),
        ]
        .iter()
        .map(|(id, path)| ImportedAsset {
            id: MediaId((*id).into()),
            path: (*path).into(),
            fingerprint: (*id).into(),
        })
        .collect(),
    })];
    for (media, info) in [
        ("itw-media", info(MediaKind::Video, 300, 1920, 1080, 1)),
        ("music-media", info(MediaKind::Audio, 240, 0, 0, 1)),
        ("logo-media", info(MediaKind::Image, 0, 400, 200, 0)),
    ] {
        commands.push(Command::SetMediaInfo(SetMediaInfo {
            media: MediaId(media.into()),
            info,
        }));
    }
    for (id, kind, name) in [
        ("s.v2", TrackKind::Video, "V2"),
        ("s.a2", TrackKind::Audio, "A2"),
    ] {
        commands.push(Command::AddTrack(AddTrack {
            id: TrackId(id.into()),
            kind,
            index: None,
            name: Some(name.into()),
        }));
    }
    commands.extend([
        add("itw", "itw-media", "s.v1", 0.0, None),
        add("music", "music-media", "s.a2", 0.0, None),
        add("logo", "logo-media", "s.v2", 0.0, Some(10.0)),
        add("cut1", "logo-media", "s.v2", 30.0, Some(5.0)),
        add("cut2", "logo-media", "s.v2", 60.0, Some(5.0)),
        add("cut3", "logo-media", "s.v2", 100.0, Some(5.0)),
        Command::SetClipEnabled(SetClipEnabled {
            clips: vec![ClipId("cut1".into()), ClipId("cut2".into())],
            enabled: false,
        }),
    ]);
    for clip in ["logo", "cut1", "cut2", "cut3"] {
        commands.push(Command::SetClipProp(SetClipProp {
            clip: ClipId(clip.into()),
            prop: PropPath::Opacity,
            value: PropValue::Number(0.5),
        }));
    }
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(&p, &tx).unwrap().project
}

struct Host {
    project: Project,
    language: String,
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            selected_clips: vec!["itw".into(), "itw.a1".into()],
            selected_media: vec![],
            playhead: s(5.0),
            language: self.language.clone(),
        }
    }
    /// L'interviewé dit « bon » trois fois.
    fn transcript(&self, media: &str) -> Option<Transcript> {
        if media != "itw-media" {
            return None;
        }
        let word = |text: &str, start: f64, end: f64| Word {
            text: text.into(),
            start,
            end,
            probability: 0.9,
        };
        let words = vec![
            word("Alors", 9.0, 9.6),
            word("bon,", 10.0, 10.3),
            word("on", 10.4, 10.6),
            word("commence.", 10.6, 11.2),
            word("Bon", 50.0, 50.25),
            word("voilà.", 50.3, 50.8),
            word("Et", 120.0, 120.3),
            word("bon", 120.5, 120.8),
            word("ensuite.", 120.9, 121.5),
            // Un faux départ (US-4.4) : « On va voir » abandonné à 200 s, repris à 201,6 s.
            word("On", 200.0, 200.2),
            word("va", 200.3, 200.5),
            word("voir", 200.6, 200.9),
            word("On", 201.6, 201.8),
            word("va", 201.9, 202.1),
            word("voir", 202.2, 202.5),
            word("le", 202.6, 202.7),
            word("résultat.", 202.8, 203.5),
        ];
        Some(Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "…".into(),
                start: 9.0,
                end: 203.5,
                words,
            }],
        })
    }
    /// Silences de l'interview : 2 s à 30 s, 1,5 s à 80 s, 0,6 s à 150 s.
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        let sequence = self.project.active().unwrap();
        let spans_for = |clip: &Clip| -> Vec<Span> {
            if clip.media().is_none_or(|m| m.0 != "itw-media") {
                return vec![];
            }
            let mut spans: Vec<Span> = [(30.0, 32.0), (80.0, 81.5), (150.0, 150.6)]
                .iter()
                .map(|&(a, b)| Span::new(a, b))
                .filter(|sp| sp.len() >= params.min_silence)
                .map(|sp| Span::new(sp.start + params.margin, sp.end - params.margin))
                .collect();
            // Prises ratées : même calcul que l'app, sur le transcript de test.
            if params.cut_retakes {
                let words = self.transcript("itw-media").map(|t| t.words());
                let found = editor_ai::retakes::find_retakes(
                    &words.unwrap_or_default(),
                    &params.hesitations,
                );
                spans.extend(found.into_iter().map(|r| r.removed));
            }
            silences::merge(spans)
        };
        Ok(silences::plan(
            sequence,
            clips,
            &spans_for,
            params.mode,
            "sil-test",
        ))
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults(&self.language)
    }
}

fn sequence(p: &Project) -> &Sequence {
    p.active().unwrap()
}

fn track<'a>(p: &'a Project, id: &str) -> &'a editor_core::model::Track {
    sequence(p).tracks.iter().find(|t| t.id.0 == id).unwrap()
}

fn clip<'a>(p: &'a Project, id: &str) -> Option<&'a Clip> {
    sequence(p)
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
}

/// Valeur d'une propriété d'un clip sur la piste `track`, au temps `t` de la timeline.
fn number_at(p: &Project, track: &str, t: f64, prop: PropPath) -> Option<f32> {
    let track = sequence(p).tracks.iter().find(|tr| tr.id.0 == track)?;
    let c = track
        .clips
        .iter()
        .find(|c| c.timeline_start <= s(t) && c.end() > s(t))?;
    let local = s(t) - c.timeline_start;
    Some(match prop {
        PropPath::VolumeDb => c.props.volume_db.value_at(local),
        PropPath::Opacity => c.props.opacity.value_at(local),
        PropPath::Scale => c.props.transform.scale.value_at(local),
        _ => return None,
    })
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

type Check = fn(&Project, &Project) -> bool;

fn checks() -> Vec<(&'static str, &'static str, Check)> {
    vec![
        (
            "Coupe tout ce qui est avant 0:12 et après 3:40",
            "Cut everything before 0:12 and after 3:40",
            |_, after| {
                let itw = track(after, "s.v1")
                    .clips
                    .iter()
                    .find(|c| c.timeline_start == Flicks::ZERO);
                near(sequence(after).duration().as_seconds_f64(), 208.0, 0.05)
                    && itw.is_some_and(|c| near(c.source_in.as_seconds_f64(), 12.0, 0.05))
            },
        ),
        (
            "Mets la musique à −18 dB",
            "Set the music to −18 dB",
            |_, after| number_at(after, "s.a2", 10.0, PropPath::VolumeDb) == Some(-18.0),
        ),
        (
            "Supprime les clips désactivés et resserre la timeline",
            "Delete the disabled clips and close the gaps",
            |_, after| {
                let none_disabled = sequence(after)
                    .tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .all(|c| c.enabled);
                // Les clips désactivés étaient sur V2 : cut3 (100 s) remonte de 10 s.
                let cut3 = clip(after, "cut3").map(|c| c.timeline_start.as_seconds_f64());
                none_disabled && cut3.is_some_and(|t| near(t, 90.0, 0.05))
            },
        ),
        (
            "Zoom progressif de 100 % à 115 % sur le clip sélectionné",
            "Progressive zoom from 100% to 115% on the selected clip",
            |_, after| {
                let start = number_at(after, "s.v1", 0.0, PropPath::Scale);
                let end = number_at(after, "s.v1", 299.9, PropPath::Scale);
                start.is_some_and(|v| near(f64::from(v), 1.0, 0.01))
                    && end.is_some_and(|v| near(f64::from(v), 1.15, 0.01))
            },
        ),
        (
            "Place le logo en haut à droite, à 40 px des bords",
            "Put the logo in the top right corner, 40 px from the edges",
            |_, after| {
                let Some(logo) = clip(after, "logo") else {
                    return false;
                };
                let p = logo.props.transform.position.value_at(Flicks::ZERO);
                // Séquence 1920×1080, logo 400×200 : centre à (960−200−40, −540+100+40).
                near(f64::from(p.x), 720.0, 2.0) && near(f64::from(p.y), -400.0, 2.0)
            },
        ),
        (
            "Coupe à chaque fois que je dis \"bon\"",
            "Cut every time I say \"bon\"",
            |_, after| {
                // Trois « bon » d'environ 0,3 s : l'interview (V1) perd entre 0,6 et 1,2 s.
                let itw: f64 = track(after, "s.v1")
                    .clips
                    .iter()
                    .map(|c| c.duration.as_seconds_f64())
                    .sum();
                (0.6..=1.2).contains(&(300.0 - itw))
            },
        ),
        (
            "Fais un fondu de 1 s à la fin de la musique",
            "Fade out the music over the last second",
            |_, after| {
                let before_fade = number_at(after, "s.a2", 238.9, PropPath::VolumeDb);
                let end = number_at(after, "s.a2", 239.99, PropPath::VolumeDb);
                before_fade.is_some_and(|v| v > -1.0) && end.is_some_and(|v| v < -30.0)
            },
        ),
        (
            "Supprime les silences de plus d'une seconde sur l'interview",
            "Remove the silences longer than one second in the interview",
            |_, after| {
                let itw: f64 = track(after, "s.v1")
                    .clips
                    .iter()
                    .map(|c| c.duration.as_seconds_f64())
                    .sum();
                // 2 s et 1,5 s, moins 0,15 s de marge de chaque côté : 2,9 s retirées.
                near(300.0 - itw, 2.9, 0.15)
            },
        ),
        (
            "Monte le volume de la voix de 3 dB entre 1:00 et 2:00",
            "Raise the voice volume by 3 dB between 1:00 and 2:00",
            |_, after| {
                let at = |t| number_at(after, "s.a1", t, PropPath::VolumeDb);
                at(90.0).is_some_and(|v| near(f64::from(v), 3.0, 0.1))
                    && at(30.0).is_some_and(|v| near(f64::from(v), 0.0, 0.1))
                    && at(150.0).is_some_and(|v| near(f64::from(v), 0.0, 0.1))
            },
        ),
        (
            "Mets en pleine opacité tous les clips de la piste 2",
            "Set all the clips of track 2 to full opacity",
            |_, after| {
                sequence(after)
                    .tracks
                    .iter()
                    .find(|t| t.id.0 == "s.v2")
                    .is_some_and(|t| {
                        t.clips
                            .iter()
                            .all(|c| c.props.opacity.value_at(Flicks::ZERO) == 1.0)
                    })
            },
        ),
    ]
}

/// Les 10 nouvelles demandes de V2 (knowledge/12) : texte, sous-titres, fondus, effets, caméra,
/// format. Celles qui demandent une fonction d'un milestone suivant (V3 à V7) sont écrites ici
/// pour garder le jeu complet, mais leur vérification arrivera avec leur milestone : `None`.
struct LiveCheck {
    fr: &'static str,
    en: &'static str,
    /// Milestone qui apporte les commandes nécessaires.
    milestone: &'static str,
    check: Option<Check>,
}

fn v2_checks() -> Vec<LiveCheck> {
    vec![
        LiveCheck {
            fr: "Crée une version carrée de cette composition, sans toucher à l'originale",
            en: "Create a square version of this composition, leaving the original as it is",
            milestone: "V1",
            check: Some(|before, after| {
                let original = |p: &Project| {
                    p.sequences
                        .iter()
                        .find(|s| s.id.0 == "s")
                        .map(|s| (s.width, s.height))
                };
                after.sequences.len() == before.sequences.len() + 1
                    && after.sequences.iter().any(|s| s.width == s.height)
                    && original(after) == original(before)
            }),
        },
        LiveCheck {
            fr: "Fais apparaître le logo en fondu sur une seconde",
            en: "Fade the logo in over one second",
            milestone: "V2",
            check: Some(|_, after| {
                let at = |t| number_at(after, "s.v2", t, PropPath::Opacity);
                // Le logo est à 50 % d'opacité : il part de 0 et y revient en 1 s.
                at(0.0).is_some_and(|v| v < 0.05)
                    && at(1.05).is_some_and(|v| near(f64::from(v), 0.5, 0.02))
            }),
        },
        LiveCheck {
            fr: "Fondu au noir sur les deux dernières secondes de l'interview",
            en: "Fade the interview to black over its last two seconds",
            milestone: "V2",
            check: Some(|_, after| {
                let at = |t| number_at(after, "s.v1", t, PropPath::Opacity);
                at(297.9).is_some_and(|v| v > 0.95) && at(299.99).is_some_and(|v| v < 0.05)
            }),
        },
        LiveCheck {
            fr: "Passe la cadence à 30 images par seconde",
            en: "Change the frame rate to 30 fps",
            milestone: "V1",
            check: Some(|_, after| sequence(after).fps == Rational::new_unchecked(30, 1)),
        },
        LiveCheck {
            fr: "Ajoute le titre « Épisode 3 » en haut de l'image pendant les 3 premières secondes",
            en: "Add the title \"Episode 3\" at the top for the first 3 seconds",
            milestone: "V3",
            check: Some(|_, after| {
                sequence(after)
                    .tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .any(|c| match &c.source {
                        editor_core::model::ClipSource::Text(text) => {
                            text.text.contains("pisode 3")
                                && c.timeline_start == Flicks::ZERO
                                && near(c.duration.as_seconds_f64(), 3.0, 0.05)
                                && c.props.transform.position.value_at(Flicks::ZERO).y < 0.0
                        }
                        _ => false,
                    })
            }),
        },
        LiveCheck {
            fr: "Accélère les 10 premières secondes à 200 %",
            en: "Speed up the first 10 seconds to 200%",
            milestone: "V4",
            check: None,
        },
        LiveCheck {
            fr: "Mets un léger flou sur le logo",
            en: "Add a slight blur to the logo",
            milestone: "V6",
            check: None,
        },
    ]
}

/// Envoie chaque demande à un vrai modèle, applique la proposition et la vérifie. Renvoie le
/// nombre de réussites au premier essai.
fn run_live(checks: &[(&'static str, &'static str, Check)]) -> usize {
    run_live_on(&project(), checks)
}

fn run_live_on(base: &Project, checks: &[(&'static str, &'static str, Check)]) -> usize {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model = std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-opus-5-5".into());
    let language = std::env::var("BOBINE_LIVE_LANG").unwrap_or_else(|_| "fr".into());
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model,
        base_url: String::new(),
        api_key: Some(key),
        demand_id: None,
    };
    let transport = HttpTransport::new(Duration::from_secs(300));
    let before = base.clone();
    let mut passed = 0;
    let mut credits = 0;
    for (i, (fr, en, check)) in checks.iter().enumerate() {
        let prompt = if language == "en" { en } else { fr };
        let host = Host {
            project: before.clone(),
            language: language.clone(),
        };
        let request = AgentRequest {
            prompt: (*prompt).into(),
            language: language.clone(),
            max_context_clips: 200,
            id_prefix: format!("ai-{i}"),
            ..AgentRequest::default()
        };
        let outcome = agent::run(
            &config,
            &request,
            &host,
            &transport,
            &mut |_, _| {},
            &mut |_| {},
            &|| false,
        );
        let verdict = match &outcome {
            Ok(o) => {
                credits += estimate_credits(
                    config.provider,
                    &config.model,
                    o.usage,
                    DEFAULT_FACTOR_MILLI,
                )
                .unwrap_or(0);
                match &o.proposal {
                    Some(p) if o.failed_attempts == 0 => {
                        let after = apply_transaction(&before, &p.transaction).unwrap().project;
                        if check(&before, &after) {
                            passed += 1;
                            "OK".to_string()
                        } else {
                            format!("WRONG {:?}", p.transaction.commands)
                        }
                    }
                    Some(_) => format!("RETRIED ({} invalid)", o.failed_attempts),
                    None => format!("NO PROPOSAL: {}", o.message),
                }
            }
            Err(e) => format!("ERROR {e}"),
        };
        println!("{:>2}. {prompt}\n    → {verdict}", i + 1);
    }
    println!(
        "\n{passed}/{} au premier essai, ≈ {credits} crédits",
        checks.len()
    );
    passed
}

#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn ten_brief_requests_with_a_frontier_model() {
    let passed = run_live(&checks());
    assert!(passed >= 8, "{passed}/10 seulement");
}

/// Les 10 demandes de V2 dont les commandes existent déjà. Même seuil : 8 sur 10, ramené au
/// nombre de demandes vérifiables (arrondi au-dessus).
#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn v2_requests_with_a_frontier_model() {
    let available: Vec<(&'static str, &'static str, Check)> = v2_checks()
        .into_iter()
        .filter_map(|c| c.check.map(|check| (c.fr, c.en, check)))
        .collect();
    for c in v2_checks().iter().filter(|c| c.check.is_none()) {
        println!("(à venir avec {}) {}", c.milestone, c.fr);
    }
    let passed = run_live(&available);
    let needed = (available.len() * 8).div_ceil(10);
    assert!(passed >= needed, "{passed}/{} seulement", available.len());
}

/// Sans appel réseau : le projet de test se construit, et aucune vérification n'est vraie
/// sur le projet non modifié (sinon elle ne prouverait rien).
#[test]
fn checks_reject_the_unedited_project() {
    let p = project();
    for (fr, _, check) in checks() {
        assert!(!check(&p, &p), "vérification trivialement vraie : {fr}");
    }
}

#[test]
fn v2_set_has_seven_requests_and_its_checks_reject_the_unedited_project() {
    let p = project();
    let set = v2_checks();
    assert_eq!(set.len(), 7);
    for c in &set {
        assert!(!c.fr.is_empty() && !c.en.is_empty());
        if let Some(check) = c.check {
            assert!(!check(&p, &p), "vérification trivialement vraie : {}", c.fr);
        }
    }
}

/// Les demandes de V4 (knowledge/12 et 06) : fondus, vitesse, transitions.
fn v4_checks() -> Vec<(&'static str, &'static str, Check)> {
    vec![
        (
            "Fais un fondu de 1 s à la fin de la musique",
            "Fade out the music over 1 second at the end",
            |_, after| {
                clip(after, "music")
                    .and_then(|c| c.props.fade_out)
                    .is_some_and(|f| near(f.duration.as_seconds_f64(), 1.0, 0.05))
            },
        ),
        (
            "Passe la musique à 200 %",
            "Play the music at 200% speed",
            |_, after| {
                clip(after, "music").is_some_and(|c| {
                    c.props.speed == editor_core::speed::Speed::Constant { rate: 2.0 }
                })
            },
        ),
    ]
}

/// Les demandes de V4 sur un vrai modèle.
#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn v4_requests_with_a_frontier_model() {
    let passed = run_live(&v4_checks());
    assert!(passed >= 2, "{passed}/2 seulement");
}

#[test]
fn v4_checks_reject_the_unedited_project() {
    let p = project();
    for (fr, _, check) in v4_checks() {
        assert!(!check(&p, &p), "vérification trivialement vraie : {fr}");
    }
}

/// Demandes de V5 (keyframes et easing) : la vérification lit les keyframes du logo.
fn v5_checks() -> Vec<(&'static str, &'static str, Check)> {
    use editor_core::model::{Animatable, Easing};
    /// L'easing de la première keyframe de l'échelle ou de la position du logo.
    fn first_easing(p: &Project) -> Option<Easing> {
        let c = clip(p, "logo")?;
        match (&c.props.transform.scale, &c.props.transform.position) {
            (Animatable::Keyframed(keys), _) if keys.len() >= 2 => keys.first().map(|k| k.easing),
            (_, Animatable::Keyframed(keys)) if keys.len() >= 2 => keys.first().map(|k| k.easing),
            _ => None,
        }
    }
    vec![
        (
            "Fais entrer le logo avec un rebond",
            "Make the logo come in with a bounce",
            |_, after| {
                first_easing(after).is_some_and(|e| match e {
                    Easing::Spring { bounce } => bounce > 0.0,
                    Easing::Bezier { y1, y2, .. } => y1 > 1.0 || y2 > 1.0,
                    _ => false,
                })
            },
        ),
        (
            "Zoome lentement sur le logo, en freinant à la fin",
            "Slowly zoom into the logo, slowing down at the end",
            |_, after| {
                first_easing(after).is_some_and(|e| match e {
                    Easing::EaseOut => true,
                    Easing::Bezier { x1, y1, .. } => y1 > x1,
                    _ => false,
                })
            },
        ),
    ]
}

/// Les demandes de V5 sur un vrai modèle.
#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn v5_requests_with_a_frontier_model() {
    let passed = run_live(&v5_checks());
    assert!(passed >= 2, "{passed}/2 seulement");
}

#[test]
fn v5_checks_reject_the_unedited_project() {
    let p = project();
    for (fr, _, check) in v5_checks() {
        assert!(!check(&p, &p), "vérification trivialement vraie : {fr}");
    }
}

/// Demandes de V7 (mouvement 2D, sans vraie 3D). Une rotation sur l'axe Y n'existe pas : l'agent
/// la rend en 2D (retournement par `scale_xy`, rotation).
fn v7_checks() -> Vec<(&'static str, &'static str, Check)> {
    use editor_core::model::{Animatable, TrackKind};
    /// Une animation qui change vraiment de valeur.
    fn moves<T: PartialEq>(anim: &Animatable<T>) -> bool {
        matches!(anim, Animatable::Keyframed(keys) if keys.windows(2).any(|w| w[0].value != w[1].value))
    }
    fn zooms_in(anim: &Animatable<f32>) -> bool {
        matches!(anim, Animatable::Keyframed(keys)
            if keys.len() >= 2 && keys.last().map(|k| k.value) > keys.first().map(|k| k.value))
    }
    fn turns(c: &Clip) -> bool {
        moves(&c.props.transform.rotation)
    }
    vec![
        (
            "Dolly in lent sur le dernier clip",
            "Slow dolly in on the last clip",
            |_, after| {
                let last = sequence(after)
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Video)
                    .flat_map(|t| t.clips.iter())
                    .max_by_key(|c| c.end());
                last.is_some_and(|c| zooms_in(&c.props.transform.scale))
            },
        ),
        (
            "Fais tourner le logo sur l'axe Y pendant tout le clip",
            "Spin the logo around the Y axis for the whole clip",
            |_, after| {
                clip(after, "logo").is_some_and(|c| turns(c) || moves(&c.props.transform.scale_xy))
            },
        ),
    ]
}

/// Les demandes de V7 sur un vrai modèle.
#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn v7_requests_with_a_frontier_model() {
    let passed = run_live(&v7_checks());
    assert!(passed >= 2, "{passed}/2 seulement");
}

#[test]
fn v7_checks_reject_the_unedited_project() {
    let p = project();
    for (fr, _, check) in v7_checks() {
        assert!(!check(&p, &p), "vérification trivialement vraie : {fr}");
    }
}

// --- Banc du parcours principal (0.3, US-10.1) ----------------------------------------------
//
// 20 demandes des étapes 3 à 6 du parcours principal (docs/socle/user-stories.md, section 1),
// sur le projet de test dont l'interview est coupée à 1:00 et 2:00, avec un fondu enchaîné de
// 0,5 s à 2:00. Critère de la v1 : 16 sur 20 au premier essai. Rejoué à chaque version
// (`just bench-bob-live`, en local avec ANTHROPIC_API_KEY).

/// Le projet de test, interview coupée à 60 s (`itw2`) et 120 s (`itw3`), fondu à 120 s.
fn main_path_project() -> Project {
    use editor_core::command::{AddTransition, SplitClip};
    use editor_core::transitions::TransitionKind;
    let base = project();
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: vec![
            Command::SplitClip(SplitClip {
                clip: ClipId("itw".into()),
                at: s(60.0),
                new_id: ClipId("itw2".into()),
            }),
            Command::SplitClip(SplitClip {
                clip: ClipId("itw2".into()),
                at: s(120.0),
                new_id: ClipId("itw3".into()),
            }),
            Command::AddTransition(AddTransition {
                id: editor_core::ids::TransitionId("tr120".into()),
                clip: ClipId("itw2".into()),
                kind: TransitionKind::Crossfade,
                duration: Some(s(0.5)),
                direction: None,
                easing: None,
                with_audio: None,
            }),
        ],
    };
    apply_transaction(&base, &tx).unwrap().project
}

fn length(p: &Project) -> f64 {
    sequence(p).duration().as_seconds_f64()
}

/// Secondes retirées de la séquence entre `before` et `after`.
fn removed(before: &Project, after: &Project) -> f64 {
    length(before) - length(after)
}

/// La transition de la piste V1 qui couvre l'instant `at` (secondes).
fn transition_at(p: &Project, at: f64) -> Option<editor_core::transitions::Transition> {
    let v1 = track(p, "s.v1");
    v1.transitions
        .iter()
        .find(|t| {
            v1.clips
                .iter()
                .find(|c| c.id == t.from)
                .is_some_and(|c| near(c.end().as_seconds_f64(), at, 0.1))
        })
        .cloned()
}

fn text_clips(p: &Project) -> Vec<&Clip> {
    sequence(p)
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| matches!(c.source, editor_core::model::ClipSource::Text(_)))
        .collect()
}

fn text_of(c: &Clip) -> &str {
    match &c.source {
        editor_core::model::ClipSource::Text(t) => &t.text,
        _ => "",
    }
}

fn itw_audio(p: &Project) -> Vec<&Clip> {
    track(p, "s.a1").clips.iter().collect()
}

fn main_path_checks() -> Vec<(&'static str, &'static str, Check)> {
    use editor_core::transitions::{TransitionDirection, TransitionKind};
    vec![
        // Étape 3 : dérush.
        (
            "Enlève les blancs de l'interview",
            "Remove the blanks in the interview",
            |b, a| near(removed(b, a), 3.2, 0.5),
        ),
        (
            "Enlève les prises ratées",
            "Remove the failed takes",
            |b, a| near(removed(b, a), 1.6, 0.3),
        ),
        (
            "Enlève les blancs et les ratés",
            "Remove the blanks and the failed takes",
            |b, a| near(removed(b, a), 4.8, 0.6),
        ),
        // Étape 4 : retouche à la main.
        (
            "Coupe la phrase « on commence »",
            "Cut the sentence \"on commence\"",
            |b, a| (0.4..=1.5).contains(&removed(b, a)),
        ),
        (
            "Déplace le plan de coupe de 1:40 à 2:30",
            "Move the cutaway at 1:40 to 2:30",
            |_, a| {
                clip(a, "cut3").is_some_and(|c| near(c.timeline_start.as_seconds_f64(), 150.0, 0.1))
            },
        ),
        (
            "Supprime le plan de coupe de 1:40",
            "Delete the cutaway at 1:40",
            |b, a| clip(a, "cut3").is_none() && near(removed(b, a), 0.0, 0.01),
        ),
        (
            "Baisse la musique sous la voix",
            "Lower the music under the voice",
            // Un réglage de la piste de musique (en direct), pas de keyframes.
            |_, a| {
                let tracks = &a.active().unwrap().tracks;
                let music = tracks.iter().any(|t| t.id.0 == "s.a2" && t.ducking.enabled);
                let voice = tracks
                    .iter()
                    .any(|t| t.role == editor_core::model::TrackRole::Voice);
                music
                    && voice
                    && clip(a, "music").is_some_and(|c| {
                        matches!(c.props.volume_db, editor_core::model::Animatable::Static(_))
                    })
            },
        ),
        (
            "Mets la musique à −20 dB",
            "Set the music to −20 dB",
            |_, a| {
                number_at(a, "s.a2", 100.0, PropPath::VolumeDb)
                    .is_some_and(|v| near(f64::from(v), -20.0, 0.5))
            },
        ),
        (
            "Fais un fondu de 2 s à la fin de la musique",
            "Fade out the music over 2 s",
            |_, a| {
                clip(a, "music").is_some_and(|c| {
                    c.props
                        .fade_out
                        .is_some_and(|f| near(f.duration.as_seconds_f64(), 2.0, 0.05))
                })
            },
        ),
        (
            "Monte la voix de 3 dB",
            "Raise the voice by 3 dB",
            |_, a| {
                let clips = itw_audio(a);
                !clips.is_empty()
                    && clips.iter().all(|c| {
                        near(
                            f64::from(c.props.volume_db.value_at(Flicks::ZERO)),
                            3.0,
                            0.3,
                        )
                    })
            },
        ),
        ("Nettoie le son de la voix", "Clean up the voice", |_, a| {
            let clips = itw_audio(a);
            !clips.is_empty() && clips.iter().all(|c| c.props.clean_voice > 0.0)
        }),
        (
            "Coupe l'interview à la tête de lecture",
            "Split the interview at the playhead",
            |_, a| {
                track(a, "s.v1")
                    .clips
                    .iter()
                    .any(|c| near(c.timeline_start.as_seconds_f64(), 5.0, 0.05))
            },
        ),
        // Étape 5 : transitions.
        (
            "Mets un fondu enchaîné d'une seconde à la coupe de 1:00",
            "Add a one-second cross dissolve on the cut at 1:00",
            |_, a| {
                transition_at(a, 60.0).is_some_and(|t| {
                    t.kind == TransitionKind::Crossfade
                        && near(t.duration.as_seconds_f64(), 1.0, 0.05)
                })
            },
        ),
        (
            "Mets une poussée vers le haut de 0,5 s à la coupe de 1:00",
            "Add a 0.5 s push upwards on the cut at 1:00",
            |_, a| {
                transition_at(a, 60.0).is_some_and(|t| {
                    t.kind == TransitionKind::Push
                        && t.direction == TransitionDirection::Up
                        && near(t.duration.as_seconds_f64(), 0.5, 0.05)
                })
            },
        ),
        (
            "Allonge la transition de 2:00 à 1,5 s",
            "Make the transition at 2:00 last 1.5 s",
            |_, a| {
                transition_at(a, 120.0)
                    .is_some_and(|t| near(t.duration.as_seconds_f64(), 1.5, 0.05))
            },
        ),
        (
            "Change la transition de 2:00 en fondu au noir",
            "Turn the transition at 2:00 into a dip to black",
            |_, a| transition_at(a, 120.0).is_some_and(|t| t.kind == TransitionKind::DipToBlack),
        ),
        (
            "Fondu au noir sur les deux dernières secondes de l'interview",
            "Fade the interview to black over its last two seconds",
            |_, a| {
                track(a, "s.v1")
                    .clips
                    .iter()
                    .max_by_key(|c| c.end())
                    .is_some_and(|c| {
                        c.props
                            .fade_out
                            .is_some_and(|f| near(f.duration.as_seconds_f64(), 2.0, 0.05))
                    })
            },
        ),
        // Étape 6 : titres.
        (
            "Ajoute un titre « Bienvenue » sur les 3 premières secondes, qui apparaît mot par mot",
            "Add a \"Welcome\" title over the first 3 seconds, appearing word by word",
            |_, a| {
                text_clips(a).iter().any(|c| {
                    let animated = match &c.source {
                        editor_core::model::ClipSource::Text(t) => {
                            !t.animators.is_empty()
                                || matches!(t.reveal, editor_core::model::Animatable::Keyframed(_))
                        }
                        _ => false,
                    };
                    c.timeline_start == Flicks::ZERO
                        && near(c.duration.as_seconds_f64(), 3.0, 0.1)
                        && (text_of(c).contains("Bienvenue") || text_of(c).contains("Welcome"))
                        && animated
                })
            },
        ),
        (
            "Ajoute le titre « Épisode 3 » en haut de l'image pendant les 3 premières secondes",
            "Add the title \"Episode 3\" at the top for the first 3 seconds",
            |_, a| {
                text_clips(a).iter().any(|c| {
                    text_of(c).contains('3')
                        && c.timeline_start == Flicks::ZERO
                        && c.props.transform.position.value_at(Flicks::ZERO).y < 0.0
                })
            },
        ),
        (
            "Fais apparaître le logo en fondu sur une seconde",
            "Fade the logo in over one second",
            |_, a| {
                clip(a, "logo").is_some_and(|c| {
                    c.props
                        .fade_in
                        .is_some_and(|f| near(f.duration.as_seconds_f64(), 1.0, 0.05))
                })
            },
        ),
    ]
}

/// Les 20 demandes du parcours principal sur un vrai modèle : 16 sur 20 au premier essai.
#[test]
#[ignore = "appelle l'API d'Anthropic avec ANTHROPIC_API_KEY (payant)"]
fn main_path_requests_with_a_frontier_model() {
    let checks = main_path_checks();
    let passed = run_live_on(&main_path_project(), &checks);
    assert!(passed >= 16, "{passed}/{} seulement", checks.len());
}

#[test]
fn main_path_set_has_twenty_requests_and_its_checks_reject_the_unedited_project() {
    let p = main_path_project();
    let checks = main_path_checks();
    assert_eq!(checks.len(), 20);
    for (fr, _, check) in checks {
        assert!(!check(&p, &p), "vérification trivialement vraie : {fr}");
    }
}

/// Sans appel réseau : les commandes renvoyées par les outils de Bob (`get_silences`,
/// `get_retakes`) passent les trois vérifications du dérush (les chiffres du banc sont justes).
#[test]
fn derush_tools_produce_what_the_main_path_checks_expect() {
    let before = main_path_project();
    let host = Host {
        project: before.clone(),
        language: "fr".into(),
    };
    let voice = serde_json::json!(["itw", "itw2", "itw3"]);
    let checks = main_path_checks();
    let cases = [
        (
            "get_silences",
            serde_json::json!({"clips": voice, "failed_takes": false}),
            0,
        ),
        ("get_retakes", serde_json::json!({"clips": voice}), 1),
        (
            "get_silences",
            serde_json::json!({"clips": voice, "failed_takes": true}),
            2,
        ),
    ];
    for (tool, input, index) in cases {
        let result = agent::run_query(&host, tool, &input).unwrap();
        // Bob passe le `cut_list` rendu tel quel à l'outil `cut_list`.
        let cuts = serde_json::json!({"label": tool, "clips": result["cut_list"]});
        let (proposal, _) = agent::propose_cuts(&before, &cuts, "ai-1").unwrap();
        let after = apply_transaction(&before, &proposal.transaction)
            .unwrap()
            .project;
        let (fr, _, check) = &checks[index];
        assert!(
            check(&before, &after),
            "{fr} : {} s retirées",
            removed(&before, &after)
        );
    }
}
