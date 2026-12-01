//! Notation d'un scénario, SANS réseau : la proposition de Bob est appliquée à une copie du
//! projet de départ, puis chaque attente de `Expect` devient une vérification. Score = part des
//! points obtenus, sur 100 (la proposition elle-même compte triple : sans elle, rien ne tient).

use crate::scenario::{Expect, flicks_to_seconds};
use editor_ai::caption_looks;
use editor_ai::transcript::Transcript;
use editor_core::captions::is_captions_track;
use editor_core::command::Command;
use editor_core::graphics::TextSource;
use editor_core::model::{Animatable, Clip, ClipSource, MediaKind, Project, Sequence};

/// Commandes jamais attendues d'une proposition de Bob, quel que soit le scénario.
pub const ALWAYS_FORBIDDEN: [&str; 2] = ["ImportMedia", "RemoveMedia"];

/// Zone sûre d'une vidéo verticale (interface de TikTok, Reels) : en fractions du cadre.
pub const SAFE_TOP: f64 = 0.15;
pub const SAFE_BOTTOM: f64 = 0.75;
pub const SAFE_RIGHT: f64 = 0.85;

/// Ce que Bob a rendu pour un scénario.
pub struct Run<'a> {
    pub before: &'a Project,
    /// Le projet après la proposition, `None` sans proposition.
    pub after: Option<&'a Project>,
    pub commands: &'a [Command],
    pub message: &'a str,
    pub steps: u32,
    pub usd: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    /// Ce qui a été mesuré (et pourquoi c'est faux).
    pub detail: String,
    pub weight: u32,
}

#[derive(Debug, Clone)]
pub struct Card {
    pub checks: Vec<Check>,
}

impl Card {
    /// Score sur 100 (100 sans aucune vérification).
    pub fn score(&self) -> u32 {
        let total: u32 = self.checks.iter().map(|c| c.weight).sum();
        let got: u32 = self.checks.iter().filter(|c| c.ok).map(|c| c.weight).sum();
        // `checked_div` : `None` quand il n'y a rien à diviser (aucune vérification).
        (got * 100 + total / 2).checked_div(total).unwrap_or(100)
    }

    pub fn failures(&self) -> Vec<&Check> {
        self.checks.iter().filter(|c| !c.ok).collect()
    }
}

/// Largeur et hauteur d'un texte en pixels de séquence (le banc les mesure avec
/// `editor-graphics`, les tests avec une estimation).
pub type Measure<'a> = dyn FnMut(&TextSource) -> (f32, f32) + 'a;

fn push(checks: &mut Vec<Check>, name: &str, ok: bool, detail: String) {
    checks.push(Check {
        name: name.to_string(),
        ok,
        detail,
        weight: 1,
    });
}

/// Valeur d'un animable au début du clip (assez pour une position ou une échelle de repos).
fn first<T: Clone>(a: &Animatable<T>) -> T {
    match a {
        Animatable::Static(v) => v.clone(),
        Animatable::Keyframed(keys) => keys[0].value.clone(),
    }
}

/// Séquences visées : celles que la proposition a créées, sinon la séquence active.
pub fn targets<'a>(before: &Project, after: &'a Project) -> Vec<&'a Sequence> {
    let created: Vec<&Sequence> = after
        .sequences
        .iter()
        .filter(|s| !before.sequences.iter().any(|b| b.id == s.id))
        .collect();
    if created.is_empty() {
        after.active().into_iter().collect()
    } else {
        created
    }
}

fn clips(seq: &Sequence) -> impl Iterator<Item = (&editor_core::model::Track, &Clip)> {
    seq.tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
}

/// Clips texte ajoutés hors des pistes de sous-titres (titres, accroches).
fn titles<'a>(before: &Project, seq: &'a Sequence) -> Vec<&'a Clip> {
    let existed = |c: &Clip| {
        before
            .sequences
            .iter()
            .any(|s| clips(s).any(|(_, b)| b.id == c.id))
    };
    clips(seq)
        .filter(|(t, c)| {
            !is_captions_track(t) && matches!(c.source, ClipSource::Text(_)) && !existed(c)
        })
        .map(|(_, c)| c)
        .collect()
}

/// Premier sous-titre de chaque piste de sous-titres.
fn caption_samples(seq: &Sequence) -> Vec<(&Clip, &TextSource)> {
    seq.tracks
        .iter()
        .filter(|t| is_captions_track(t))
        .filter_map(|t| t.clips.iter().next())
        .filter_map(|c| match &c.source {
            ClipSource::Text(text) => Some((c, text.as_ref())),
            _ => None,
        })
        .collect()
}

/// Le look de `presets/captions.json` qui a donné ce sous-titre (police, graisse, mot actif).
pub fn look_of(text: &TextSource, seq: &Sequence) -> Option<String> {
    caption_looks::names().into_iter().find_map(|name| {
        let look = caption_looks::look(name, seq)?;
        let same_font = look.style.font_family.as_ref() == Some(&text.style.font_family)
            && look.style.font_weight == Some(text.style.font_weight);
        let mode = |h: &Option<editor_core::captions::CaptionHighlight>| h.as_ref().map(|h| h.mode);
        let highlight = text.caption.as_ref().and_then(|c| c.highlight.clone());
        (same_font && mode(&look.highlight) == mode(&highlight)).then(|| name.to_string())
    })
}

/// Bords d'un texte en fractions du cadre : (haut, bas, gauche, droite).
fn bounds(clip: &Clip, text: &TextSource, seq: &Sequence, measure: &mut Measure) -> [f64; 4] {
    let (w, h) = measure(text);
    let scale = f64::from(first(&clip.props.transform.scale));
    let at = first(&clip.props.transform.position);
    let (sw, sh) = (f64::from(seq.width), f64::from(seq.height));
    let cx = sw / 2.0 + f64::from(at.x);
    let cy = sh / 2.0 + f64::from(at.y);
    let (hw, hh) = (f64::from(w) * scale / 2.0, f64::from(h) * scale / 2.0);
    [
        (cy - hh) / sh,
        (cy + hh) / sh,
        (cx - hw) / sw,
        (cx + hw) / sw,
    ]
}

/// Un clip vidéo suit ou décale l'image (recadrage sur le visage) dans une séquence verticale.
fn reframed(seq: &Sequence, project: &Project) -> bool {
    seq.height > seq.width
        && clips(seq).any(|(_, c)| {
            let video = c
                .media()
                .and_then(|m| project.asset(m))
                .and_then(|a| a.info.as_ref())
                .is_some_and(|i| i.kind == MediaKind::Video);
            let moved = match &c.props.transform.position {
                Animatable::Keyframed(_) => true,
                Animatable::Static(p) => p.x.abs() > 1.0,
            };
            video && moved
        })
}

/// Français plutôt qu'anglais : petits mots les plus fréquents de chaque langue.
pub fn looks_french(text: &str) -> bool {
    let lower = format!(" {} ", text.to_lowercase().replace(['\n', ',', '.'], " "));
    let count = |words: &[&str]| {
        words
            .iter()
            .map(|w| lower.matches(&format!(" {w} ")).count())
            .sum::<usize>()
    };
    let fr = count(&[
        "le", "la", "les", "de", "des", "du", "et", "est", "un", "une", "pour", "que", "qui",
        "dans", "sur", "pas", "j'ai",
    ]);
    let en = count(&[
        "the", "and", "is", "of", "to", "for", "that", "with", "in", "it", "i", "you",
    ]);
    fr > en
}

/// Toutes les vérifications d'un scénario.
pub fn score(
    expect: &Expect,
    run: &Run,
    transcript: &dyn Fn(&str) -> Option<Transcript>,
    measure: &mut Measure,
) -> Card {
    let mut checks = Vec::new();
    let has = run.after.is_some();
    if let Some(wanted) = expect.proposal {
        checks.push(Check {
            name: "proposition".into(),
            ok: wanted == has,
            detail: format!(
                "{} attendue, {}",
                if wanted { "une" } else { "aucune" },
                if has { "une rendue" } else { "aucune rendue" }
            ),
            weight: 3,
        });
    }
    push(
        &mut checks,
        "réponse en français",
        looks_french(run.message),
        format!("« {} »", run.message.chars().take(80).collect::<String>()),
    );
    if let Some(any) = &expect.reply_contains_any {
        let lower = run.message.to_lowercase();
        let found = any.iter().find(|w| lower.contains(&w.to_lowercase()));
        push(
            &mut checks,
            "réponse attendue",
            found.is_some(),
            found.map_or(format!("aucun de {any:?}"), |w| format!("contient « {w} »")),
        );
    }
    if let Some(max) = expect.max_steps {
        push(
            &mut checks,
            "étapes",
            run.steps <= max,
            format!("{} appels (≤ {max})", run.steps),
        );
    }
    if let Some(max) = expect.max_usd {
        push(
            &mut checks,
            "coût",
            run.usd <= max,
            format!("{:.3} $ (≤ {max} $)", run.usd),
        );
    }
    let types: Vec<String> = run
        .commands
        .iter()
        .filter_map(|c| serde_json::to_value(c).ok())
        .filter_map(|v| v["type"].as_str().map(str::to_string))
        .collect();
    if has {
        let banned: Vec<&String> = types
            .iter()
            .filter(|t| ALWAYS_FORBIDDEN.contains(&t.as_str()) || expect.forbidden.contains(*t))
            .collect();
        push(
            &mut checks,
            "commandes permises",
            banned.is_empty(),
            if banned.is_empty() {
                format!("{} commandes", types.len())
            } else {
                format!("interdites : {banned:?}")
            },
        );
    }
    // Sans proposition, chaque attente sur le résultat échoue (rien n'a été fait).
    let Some(after) = run.after else {
        let wanted_result = expect.new_sequences.is_some()
            || expect.duration_s.is_some()
            || expect.vertical.is_some()
            || expect.captions.is_some()
            || expect.titles_min.is_some()
            || expect.reframed.is_some()
            || expect.visual_clips_min.is_some();
        if wanted_result && expect.proposal == Some(true) {
            push(
                &mut checks,
                "résultat",
                false,
                "rien à vérifier sans proposition".into(),
            );
        }
        return Card { checks };
    };
    let before = run.before;
    let seqs = targets(before, after);
    let created = after.sequences.len() as i64 - before.sequences.len() as i64;
    if let Some([min, max]) = expect.new_sequences {
        let ok = created >= min as i64 && created <= max as i64;
        push(
            &mut checks,
            "séquences créées",
            ok,
            format!("{created} (attendu {min} à {max})"),
        );
    }
    if let Some([min, max]) = expect.duration_s {
        let lengths: Vec<f64> = seqs
            .iter()
            .map(|s| flicks_to_seconds(s.duration()))
            .collect();
        let ok = !lengths.is_empty() && lengths.iter().all(|l| *l >= min && *l <= max);
        let shown: Vec<String> = lengths.iter().map(|l| format!("{l:.1} s")).collect();
        push(
            &mut checks,
            "durées",
            ok,
            format!("{} (attendu {min} à {max} s)", shown.join(", ")),
        );
    }
    if let Some(wanted) = expect.vertical {
        let ok = seqs.iter().all(|s| (s.height > s.width) == wanted);
        let shown: Vec<String> = seqs
            .iter()
            .map(|s| format!("{}×{}", s.width, s.height))
            .collect();
        push(&mut checks, "format", ok, shown.join(", "));
    }
    if let Some(wanted) = expect.captions {
        let with: usize = seqs
            .iter()
            .filter(|s| !caption_samples(s).is_empty())
            .count();
        let ok = if wanted {
            with == seqs.len()
        } else {
            with == 0
        };
        push(
            &mut checks,
            "sous-titres",
            ok,
            format!("{with} séquence(s) sur {} en ont", seqs.len()),
        );
    }
    if let Some(accepted) = &expect.caption_looks {
        let looks: Vec<String> = seqs
            .iter()
            .flat_map(|s| {
                caption_samples(s)
                    .into_iter()
                    .map(|(_, t)| look_of(t, s).unwrap_or_else(|| "inconnu".into()))
            })
            .collect();
        let ok = !looks.is_empty() && looks.iter().all(|l| accepted.contains(l));
        push(
            &mut checks,
            "look des sous-titres",
            ok,
            format!("{looks:?} (attendu {accepted:?})"),
        );
    }
    if let Some(min) = expect.titles_min {
        let count: usize = seqs.iter().map(|s| titles(before, s).len()).sum();
        push(
            &mut checks,
            "titres",
            count >= min,
            format!("{count} (au moins {min})"),
        );
    }
    if let Some(within) = expect.title_within_s {
        let ok = seqs.iter().all(|s| {
            titles(before, s)
                .iter()
                .any(|c| flicks_to_seconds(c.timeline_start) <= within)
        });
        push(
            &mut checks,
            "titre d'accroche",
            ok,
            format!("un titre dans les {within} premières secondes"),
        );
    }
    if let Some(wanted) = expect.reframed {
        let ok = seqs.iter().all(|s| reframed(s, after) == wanted);
        push(
            &mut checks,
            "recadrage",
            ok,
            "séquence verticale et clip vidéo qui suit le visage".into(),
        );
    }
    if let Some(min) = expect.visual_clips_min {
        let counts: Vec<usize> = seqs
            .iter()
            .map(|s| {
                clips(s)
                    .filter(|(_, c)| {
                        c.media()
                            .and_then(|m| after.asset(m))
                            .and_then(|a| a.info.as_ref())
                            .is_some_and(|i| i.kind != MediaKind::Audio)
                    })
                    .count()
            })
            .collect();
        push(
            &mut checks,
            "plans",
            counts.iter().all(|n| *n >= min),
            format!("{counts:?} (au moins {min})"),
        );
    }
    if let Some(wanted) = expect.audio {
        let ok = seqs.iter().all(|s| {
            clips(s)
                .any(|(t, c)| t.kind == editor_core::model::TrackKind::Audio && c.media().is_some())
                == wanted
        });
        push(
            &mut checks,
            "son",
            ok,
            "un clip son dans la séquence".into(),
        );
    }
    if expect.no_cut_in_word.unwrap_or(true) {
        // Le rapport de l'autocritique, séquence par séquence visée.
        let mut inside = 0;
        let mut examples = Vec::new();
        for seq in &seqs {
            let mut view = after.clone();
            view.active_sequence = seq.id.clone();
            let report = editor_ai::review::report(before, &view, transcript);
            for line in report.lines().filter(|l| l.contains("inside the word")) {
                inside += 1;
                if examples.len() < 3 {
                    examples.push(line.trim().to_string());
                }
            }
        }
        push(
            &mut checks,
            "coupes entre les mots",
            inside == 0,
            if inside == 0 {
                "aucune coupe dans un mot".into()
            } else {
                format!("{inside} coupe(s) dans un mot : {}", examples.join(" | "))
            },
        );
    }
    let vertical_targets: Vec<&&Sequence> = seqs.iter().filter(|s| s.height > s.width).collect();
    if expect.safe_zone.unwrap_or(!vertical_targets.is_empty()) {
        let mut outside = Vec::new();
        let mut seen = 0;
        for seq in &vertical_targets {
            let mut texts: Vec<(&Clip, &TextSource)> = caption_samples(seq);
            texts.extend(
                titles(before, seq)
                    .into_iter()
                    .filter_map(|c| match &c.source {
                        ClipSource::Text(t) => Some((c, t.as_ref())),
                        _ => None,
                    }),
            );
            for (clip, text) in texts {
                seen += 1;
                let [top, bottom, _, right] = bounds(clip, text, seq, measure);
                if top < SAFE_TOP - 1e-6 || bottom > SAFE_BOTTOM + 1e-6 || right > SAFE_RIGHT + 1e-6
                {
                    outside.push(format!(
                        "« {} » {:.0}-{:.0} % de haut, bord droit à {:.0} %",
                        text.text.chars().take(24).collect::<String>(),
                        top * 100.0,
                        bottom * 100.0,
                        right * 100.0
                    ));
                }
            }
        }
        push(
            &mut checks,
            "zone sûre",
            outside.is_empty(),
            if outside.is_empty() {
                format!("{seen} texte(s) dans la zone")
            } else {
                outside.join(" | ")
            },
        );
    }
    Card { checks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::seconds_to_flicks;
    use editor_ai::transcript::{Segment, Word};
    use editor_core::{Origin, Transaction, apply_transaction};
    use serde_json::json;

    /// Estimation grossière : 0,6 em par lettre, une ligne.
    fn estimate(text: &TextSource) -> (f32, f32) {
        let size = text.style.font_size;
        (text.text.chars().count() as f32 * size * 0.6, size * 1.2)
    }

    fn apply(p: &Project, commands: serde_json::Value) -> Project {
        let commands: Vec<Command> = serde_json::from_value(commands).unwrap();
        let tx = Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands,
        };
        apply_transaction(p, &tx).unwrap().project
    }

    /// Média de 20 s en 1920×1080 posé sur V1 ; mots « Bonjour à tous. On commence. ».
    fn start() -> Project {
        let p = Project::new(
            editor_core::ids::ProjectId("p".into()),
            editor_core::ids::SequenceId("s".into()),
        );
        apply(
            &p,
            json!([
                {"type": "ImportMedia", "assets": [{"id": "m", "path": "/a.mp4", "fingerprint": "m"}]},
                {"type": "SetMediaInfo", "media": "m", "info": {"kind": "video",
                    "duration": seconds_to_flicks(20.0).0, "width": 1920, "height": 1080,
                    "fps": {"num": 30, "den": 1}, "audio_streams": 0}},
                {"type": "AddClip", "id": "c", "media": "m", "track": "s.v1", "at": 0}
            ]),
        )
    }

    fn transcript(media: &str) -> Option<Transcript> {
        let w = |text: &str, start: f64, end: f64| Word {
            text: text.into(),
            start,
            end,
            probability: 0.9,
        };
        (media == "m").then(|| Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "…".into(),
                start: 0.0,
                end: 4.0,
                words: vec![
                    w("Bonjour", 0.0, 0.5),
                    w("à", 0.6, 0.7),
                    w("tous.", 0.8, 1.5),
                    w("On", 2.0, 2.3),
                    w("commence.", 2.4, 3.0),
                ],
            }],
        })
    }

    fn card(expect: &Expect, before: &Project, after: Option<&Project>, message: &str) -> Card {
        let commands = Vec::new();
        let run = Run {
            before,
            after,
            commands: &commands,
            message,
            steps: 3,
            usd: 0.05,
        };
        score(expect, &run, &transcript, &mut estimate)
    }

    #[test]
    fn a_pure_question_answered_without_proposal_scores_full_marks() {
        let p = start();
        let expect = Expect {
            proposal: Some(false),
            reply_contains_any: Some(vec!["0:52".into()]),
            max_steps: Some(4),
            ..Expect::default()
        };
        let c = card(
            &expect,
            &p,
            None,
            "L'intro dure 52 secondes : elle finit à 0:52, avant le partenariat.",
        );
        assert_eq!(c.score(), 100, "{:?}", c.failures());
    }

    #[test]
    fn a_missing_proposal_fails_the_result_and_weighs_three_points() {
        let p = start();
        let expect = Expect {
            proposal: Some(true),
            duration_s: Some([5.0, 10.0]),
            ..Expect::default()
        };
        let c = card(&expect, &p, None, "Je ne peux pas faire ça pour le moment.");
        let failed: Vec<&str> = c.failures().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(failed, ["proposition", "résultat"]);
        // 1 point (la langue) sur 3 + 1 + 1.
        assert_eq!(c.score(), 20);
    }

    #[test]
    fn a_reply_in_english_fails_the_language_check() {
        assert!(!looks_french(
            "I cut the intro and the silences, it is shorter now."
        ));
        assert!(looks_french(
            "J'ai coupé l'intro et les silences : la vidéo est plus courte."
        ));
    }

    #[test]
    fn a_cut_inside_a_word_is_caught_by_the_review_report() {
        let p = start();
        // Coupe 0,2 à 0,65 s : commence dans « Bonjour », finit dans « à ».
        let inside = apply(
            &p,
            json!([{"type": "RippleDeleteRange", "tracks": ["s.v1"], "id_prefix": "r", "start": seconds_to_flicks(0.2).0,
                "end": seconds_to_flicks(0.65).0}]),
        );
        let clean = apply(
            &p,
            json!([{"type": "RippleDeleteRange", "tracks": ["s.v1"], "id_prefix": "r", "start": seconds_to_flicks(1.6).0,
                "end": seconds_to_flicks(1.9).0}]),
        );
        let expect = Expect {
            proposal: Some(true),
            ..Expect::default()
        };
        let bad = card(
            &expect,
            &p,
            Some(&inside),
            "J'ai coupé le début de la phrase.",
        );
        assert!(
            bad.failures()
                .iter()
                .any(|f| f.name == "coupes entre les mots")
        );
        let good = card(
            &expect,
            &p,
            Some(&clean),
            "J'ai coupé le blanc entre les deux phrases.",
        );
        assert_eq!(good.score(), 100, "{:?}", good.failures());
    }

    #[test]
    fn new_vertical_sequences_are_counted_and_measured() {
        let p = start();
        let after = apply(
            &p,
            json!([
                {"type": "CreateSequence", "id": "s2", "name": "TikTok 1", "width": 1080, "height": 1920,
                 "fps": {"num": 30, "den": 1}},
                {"type": "AddClip", "id": "x", "media": "m", "track": "s2.v1", "at": 0,
                 "duration": seconds_to_flicks(8.0).0}
            ]),
        );
        let expect = Expect {
            proposal: Some(true),
            new_sequences: Some([1, 1]),
            duration_s: Some([5.0, 10.0]),
            vertical: Some(true),
            captions: Some(true),
            ..Expect::default()
        };
        let c = card(
            &expect,
            &p,
            Some(&after),
            "J'ai créé une séquence verticale de 8 s.",
        );
        let failed: Vec<&str> = c.failures().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(failed, ["sous-titres"], "{:?}", c.checks);
    }

    #[test]
    fn a_title_outside_the_vertical_safe_zone_fails() {
        let p = start();
        let vertical = apply(
            &p,
            json!([{"type": "SetSequenceSettings", "width": 1080, "height": 1920, "auto_settings": false}]),
        );
        let title = |y: f64| {
            apply(
                &vertical,
                json!([
                    {"type": "AddTrack", "id": "t", "kind": "video", "index": 0},
                    {"type": "AddTextClip", "id": "ttl", "track": "t", "at": 0,
                     "duration": seconds_to_flicks(2.0).0, "text": "Accroche", "position": {"x": 0.0, "y": y}}
                ]),
            )
        };
        let expect = Expect {
            proposal: Some(true),
            titles_min: Some(1),
            title_within_s: Some(1.0),
            ..Expect::default()
        };
        // Centre à 10 % de la hauteur : au-dessus de 15 %.
        let high = title(-0.4 * 1920.0);
        let c = card(
            &expect,
            &vertical,
            Some(&high),
            "J'ai ajouté un titre en haut.",
        );
        let failed: Vec<&str> = c.failures().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(failed, ["zone sûre"], "{:?}", c.checks);
        // Centre à 30 % : dans la zone.
        let good = title(-0.2 * 1920.0);
        let c = card(
            &expect,
            &vertical,
            Some(&good),
            "J'ai ajouté un titre en haut.",
        );
        assert_eq!(c.score(), 100, "{:?}", c.failures());
    }

    #[test]
    fn a_forbidden_command_fails_the_command_check() {
        let p = start();
        let commands: Vec<Command> = serde_json::from_value(json!([
            {"type": "ImportMedia", "assets": [{"id": "n", "path": "/b.mp4", "fingerprint": "n"}]}
        ]))
        .unwrap();
        let after = apply(&p, serde_json::to_value(&commands).unwrap());
        let run = Run {
            before: &p,
            after: Some(&after),
            commands: &commands,
            message: "J'ai importé un média.",
            steps: 2,
            usd: 0.01,
        };
        let c = score(&Expect::default(), &run, &transcript, &mut estimate);
        assert!(c.failures().iter().any(|f| f.name == "commandes permises"));
    }
}
