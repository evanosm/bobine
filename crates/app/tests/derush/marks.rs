//! Marques humaines du banc du dérush et mesures GRATUITES (fonctions pures, sans réseau).
//!
//! L'utilisateur marque UNE fois les moments qu'un humain garderait (`bench/derush/marks/<scénario>.json`).
//! Le dérush rend des plages (gardé, à voir, écarté) ; on mesure ce qu'il a retrouvé.

use serde::{Deserialize, Serialize};

/// Part d'un moment marqué qu'une plage gardée ou à voir doit couvrir pour qu'il compte retrouvé.
pub const COVERAGE: f64 = 0.5;
/// Objectif de rappel (docs/ia/derush-et-effets-v1.md) : ne jamais perdre un bon moment.
pub const RECALL_GOAL: f64 = 0.95;

/// Un moment qu'un humain garderait.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// Id du média du banc (`assur-1`, `podcast`, `gaming`).
    pub media: String,
    pub from_s: f64,
    pub to_s: f64,
    #[serde(default)]
    pub label: String,
    /// Indispensable : le perdre est la pire erreur (compté à part).
    #[serde(default)]
    pub must: bool,
    /// Ce moment a été choisi parmi plusieurs prises (ou caméras) : la prise attendue est celle-ci,
    /// le dérush doit garder CETTE plage et pas une autre prise de la même phrase.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub take: bool,
}

/// L'état d'une plage rendue par le dérush.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Kept,
    Maybe,
    Rejected,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Kept => "gardé",
            State::Maybe => "à voir",
            State::Rejected => "écarté",
        }
    }
}

/// Une plage posée par le dérush sur un média (secondes du média).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Span {
    pub media: String,
    pub from_s: f64,
    pub to_s: f64,
    pub state: State,
    pub group: Option<String>,
    /// La raison donnée par le modèle.
    pub label: String,
}

/// Ce que le dérush a retrouvé des marques.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measures {
    pub marked: usize,
    pub found: usize,
    /// Part des marques couvertes à `COVERAGE` au moins par une plage gardée ou à voir.
    pub recall: Option<f64>,
    pub must_marked: usize,
    pub must_found: usize,
    pub must_recall: Option<f64>,
    /// Marques perdues (indices dans la liste donnée).
    pub missed: Vec<usize>,
    /// Durée marquée, durée gardée (« gardé » seul) et durée gardée ou à voir, en secondes.
    pub marked_s: f64,
    pub kept_s: f64,
    pub kept_or_maybe_s: f64,
    /// Durée gardée ou à voir sur durée marquée : la charge de relecture (1 = juste ce qu'il faut).
    pub surplus: Option<f64>,
    /// Marques « prise attendue » et part où la plage la plus proche est bien gardée.
    pub takes: usize,
    pub takes_right: usize,
    /// Écart médian des bornes (images) entre une marque retrouvée et la plage qui la couvre.
    pub start_error_frames: Option<f64>,
    pub end_error_frames: Option<f64>,
}

/// Union d'intervalles, triés et fusionnés.
fn merged(mut spans: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    spans.retain(|(a, b)| b > a);
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

fn total(spans: &[(f64, f64)]) -> f64 {
    spans.iter().map(|(a, b)| b - a).sum()
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn ratio(part: usize, whole: usize) -> Option<f64> {
    (whole > 0).then(|| part as f64 / whole as f64)
}

/// Les plages d'un média dans un des états demandés, fusionnées.
fn union_of(spans: &[Span], media: &str, wanted: &[State]) -> Vec<(f64, f64)> {
    merged(
        spans
            .iter()
            .filter(|s| s.media == media && wanted.contains(&s.state))
            .map(|s| (s.from_s, s.to_s))
            .collect(),
    )
}

/// La plage de `media` (dans un des états demandés) qui recouvre le plus `window`.
fn closest<'a>(
    spans: &'a [Span],
    media: &str,
    window: (f64, f64),
    wanted: &[State],
) -> Option<&'a Span> {
    spans
        .iter()
        .filter(|s| s.media == media && wanted.contains(&s.state))
        .max_by(|a, b| {
            overlap(window, (a.from_s, a.to_s)).total_cmp(&overlap(window, (b.from_s, b.to_s)))
        })
}

/// Mesure ce que `spans` retrouve de `marks`. `fps` : cadence des médias, pour les écarts en images.
pub fn measure(marks: &[Mark], spans: &[Span], fps: f64) -> Measures {
    let mut medias: Vec<&str> = marks.iter().map(|m| m.media.as_str()).collect();
    medias.sort_unstable();
    medias.dedup();
    let marked_s: f64 = medias
        .iter()
        .map(|media| {
            total(&merged(
                marks
                    .iter()
                    .filter(|m| m.media == *media)
                    .map(|m| (m.from_s, m.to_s))
                    .collect(),
            ))
        })
        .sum();
    let kept_s: f64 = medias
        .iter()
        .map(|m| total(&union_of(spans, m, &[State::Kept])))
        .sum();
    let kept_or_maybe_s: f64 = medias
        .iter()
        .map(|m| total(&union_of(spans, m, &[State::Kept, State::Maybe])))
        .sum();
    let live = [State::Kept, State::Maybe];
    let all = [State::Kept, State::Maybe, State::Rejected];
    let (mut found, mut must_marked, mut must_found) = (0, 0, 0);
    let (mut takes, mut takes_right) = (0, 0);
    let mut missed = Vec::new();
    let (mut start_errors, mut end_errors) = (Vec::new(), Vec::new());
    for (i, mark) in marks.iter().enumerate() {
        let window = (mark.from_s, mark.to_s);
        let length = (window.1 - window.0).max(1e-6);
        let covered: f64 = union_of(spans, &mark.media, &live)
            .iter()
            .map(|s| overlap(window, *s))
            .sum();
        let is_found = covered / length >= COVERAGE;
        if mark.must {
            must_marked += 1;
        }
        if is_found {
            found += 1;
            if mark.must {
                must_found += 1;
            }
            if let Some(best) = closest(spans, &mark.media, window, &live) {
                start_errors.push((best.from_s - window.0).abs() * fps);
                end_errors.push((best.to_s - window.1).abs() * fps);
            }
        } else {
            missed.push(i);
        }
        if mark.take {
            takes += 1;
            // La prise attendue : la plage (de n'importe quel état) qui recouvre le plus la marque
            // doit être gardée ou à voir, pas écartée au profit d'une autre prise.
            let right = closest(spans, &mark.media, window, &all).is_some_and(|s| {
                overlap(window, (s.from_s, s.to_s)) / length >= COVERAGE
                    && s.state != State::Rejected
            });
            if right {
                takes_right += 1;
            }
        }
    }
    Measures {
        marked: marks.len(),
        found,
        recall: ratio(found, marks.len()),
        must_marked,
        must_found,
        must_recall: ratio(must_found, must_marked),
        missed,
        marked_s,
        kept_s,
        kept_or_maybe_s,
        surplus: (marked_s > 0.0).then(|| kept_or_maybe_s / marked_s),
        takes,
        takes_right,
        start_error_frames: median(start_errors),
        end_error_frames: median(end_errors),
    }
}

/// Les marques d'un projet Bobine : `favorites` = (média du banc, début, fin, étiquette) des plages
/// « favori » posées à la main (touche F du moniteur source). Une étiquette qui commence par `!`
/// marque un moment indispensable.
pub fn marks_from_favorites(favorites: &[(String, f64, f64, String)]) -> Vec<Mark> {
    let mut marks: Vec<Mark> = favorites
        .iter()
        .map(|(media, from_s, to_s, label)| {
            let label = label.trim();
            Mark {
                media: media.clone(),
                from_s: round_ms(*from_s),
                to_s: round_ms(*to_s),
                label: label.trim_start_matches('!').trim().to_string(),
                must: label.starts_with('!'),
                take: false,
            }
        })
        .collect();
    marks.sort_by(|a, b| a.media.cmp(&b.media).then(a.from_s.total_cmp(&b.from_s)));
    marks
}

fn round_ms(s: f64) -> f64 {
    (s * 1000.0).round() / 1000.0
}

/// Un fichier de marques est cohérent : bornes dans l'ordre, médias du scénario, au moins une marque.
pub fn check_marks(marks: &[Mark], allowed: &[String]) -> Result<(), String> {
    if marks.is_empty() {
        return Err("aucune marque".into());
    }
    for m in marks {
        if !allowed.contains(&m.media) {
            return Err(format!("média {} hors du scénario", m.media));
        }
        if !(m.from_s >= 0.0 && m.to_s > m.from_s) {
            return Err(format!(
                "marque « {} » de {} : bornes {}-{} invalides",
                m.label, m.media, m.from_s, m.to_s
            ));
        }
    }
    Ok(())
}

/// Secondes en `m:ss`.
pub fn clock(s: f64) -> String {
    let t = s.max(0.0).round() as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

pub fn percent(v: Option<f64>) -> String {
    v.map_or("-".into(), |v| format!("{:.0} %", v * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(media: &str, from_s: f64, to_s: f64) -> Mark {
        Mark {
            media: media.into(),
            from_s,
            to_s,
            label: String::new(),
            must: false,
            take: false,
        }
    }

    fn span(media: &str, from_s: f64, to_s: f64, state: State) -> Span {
        Span {
            media: media.into(),
            from_s,
            to_s,
            state,
            group: None,
            label: String::new(),
        }
    }

    #[test]
    fn a_marked_moment_is_found_when_a_kept_or_maybe_range_covers_half_of_it() {
        let marks = [
            mark("a", 10.0, 20.0),
            mark("a", 30.0, 40.0),
            mark("a", 50.0, 60.0),
        ];
        let spans = [
            span("a", 9.0, 21.0, State::Kept),
            // Couvre 4 s sur 10 : pas retrouvé.
            span("a", 30.0, 34.0, State::Kept),
            // « À voir » compte comme retrouvé.
            span("a", 50.0, 56.0, State::Maybe),
            // Écarté : ne compte pas.
            span("a", 30.0, 40.0, State::Rejected),
        ];
        let m = measure(&marks, &spans, 25.0);
        assert_eq!((m.marked, m.found), (3, 2));
        assert_eq!(m.missed, vec![1]);
        assert!((m.recall.unwrap() - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_moment_covered_by_two_adjacent_ranges_counts_as_found() {
        let marks = [mark("a", 10.0, 20.0)];
        let spans = [
            span("a", 10.0, 14.0, State::Kept),
            span("a", 14.0, 19.0, State::Maybe),
        ];
        assert_eq!(measure(&marks, &spans, 25.0).found, 1);
    }

    #[test]
    fn a_range_of_another_media_never_covers_a_moment() {
        let marks = [mark("a", 10.0, 20.0)];
        let spans = [span("b", 10.0, 20.0, State::Kept)];
        assert_eq!(measure(&marks, &spans, 25.0).found, 0);
    }

    #[test]
    fn must_moments_are_counted_apart_from_the_others() {
        let mut vital = mark("a", 0.0, 5.0);
        vital.must = true;
        let mut lost = mark("a", 20.0, 25.0);
        lost.must = true;
        let marks = [vital, mark("a", 10.0, 15.0), lost];
        let spans = [
            span("a", 0.0, 5.0, State::Kept),
            span("a", 10.0, 15.0, State::Kept),
        ];
        let m = measure(&marks, &spans, 25.0);
        assert_eq!((m.must_marked, m.must_found), (2, 1));
        assert_eq!(m.must_recall, Some(0.5));
        assert_eq!(m.recall, Some(2.0 / 3.0));
    }

    #[test]
    fn the_surplus_is_the_kept_duration_over_the_marked_duration() {
        let marks = [mark("a", 0.0, 10.0)];
        // 10 s gardées + 10 s à voir pour 10 s marquées ; l'écarté ne compte pas.
        let spans = [
            span("a", 0.0, 10.0, State::Kept),
            span("a", 20.0, 30.0, State::Maybe),
            span("a", 40.0, 90.0, State::Rejected),
        ];
        let m = measure(&marks, &spans, 25.0);
        assert!((m.marked_s - 10.0).abs() < 1e-9);
        assert!((m.kept_s - 10.0).abs() < 1e-9);
        assert!((m.surplus.unwrap() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn overlapping_marks_are_not_counted_twice_in_the_marked_duration() {
        let marks = [mark("a", 0.0, 10.0), mark("a", 5.0, 12.0)];
        let m = measure(&marks, &[], 25.0);
        assert!((m.marked_s - 12.0).abs() < 1e-9);
        assert_eq!(m.found, 0);
    }

    #[test]
    fn the_expected_take_is_right_only_when_the_closest_range_is_kept() {
        let mut first = mark("a", 10.0, 14.0);
        first.take = true;
        let mut second = mark("a", 30.0, 34.0);
        second.take = true;
        let spans = [
            span("a", 10.0, 14.0, State::Kept),
            // L'autre prise de la phrase est choisie à la place de celle qu'un humain garde.
            span("a", 30.0, 34.0, State::Rejected),
            span("a", 40.0, 44.0, State::Kept),
        ];
        let m = measure(&[first, second], &spans, 25.0);
        assert_eq!((m.takes, m.takes_right), (2, 1));
    }

    #[test]
    fn the_bound_gap_is_the_median_in_frames_between_marks_and_covering_ranges() {
        let marks = [
            mark("a", 10.0, 20.0),
            mark("a", 30.0, 40.0),
            mark("a", 50.0, 60.0),
        ];
        let spans = [
            span("a", 10.0, 20.0, State::Kept),
            span("a", 30.2, 40.2, State::Kept),
            span("a", 50.4, 60.4, State::Kept),
        ];
        let m = measure(&marks, &spans, 25.0);
        // Écarts de début : 0, 5 et 10 images ; médiane 5.
        assert_eq!(m.start_error_frames.map(f64::round), Some(5.0));
        assert_eq!(m.end_error_frames.map(f64::round), Some(5.0));
    }

    #[test]
    fn measures_on_an_empty_marking_have_no_ratio() {
        let m = measure(&[], &[span("a", 0.0, 5.0, State::Kept)], 25.0);
        assert_eq!((m.recall, m.surplus, m.must_recall), (None, None, None));
    }

    #[test]
    fn favorites_become_marks_and_a_bang_makes_one_vital() {
        let favorites = vec![
            ("b".to_string(), 12.3456, 15.0, "  chute  ".to_string()),
            ("a".to_string(), 3.0, 5.0, "! le chiffre clé".to_string()),
            ("a".to_string(), 1.0, 2.0, String::new()),
        ];
        let marks = marks_from_favorites(&favorites);
        let found: Vec<_> = marks.iter().map(|m| (m.media.as_str(), m.from_s)).collect();
        assert_eq!(found, vec![("a", 1.0), ("a", 3.0), ("b", 12.346)]);
        assert!(marks[1].must && marks[1].label == "le chiffre clé");
        assert!(!marks[0].must && !marks[2].must);
        assert_eq!(marks[2].label, "chute");
    }

    #[test]
    fn a_marks_file_with_a_backwards_range_or_a_foreign_media_is_refused() {
        let allowed = vec!["a".to_string()];
        assert!(check_marks(&[mark("a", 1.0, 2.0)], &allowed).is_ok());
        assert!(check_marks(&[mark("a", 5.0, 2.0)], &allowed).is_err());
        assert!(check_marks(&[mark("z", 1.0, 2.0)], &allowed).is_err());
        assert!(check_marks(&[], &allowed).is_err());
    }

    #[test]
    fn a_marks_file_reads_with_optional_fields_left_out() {
        let marks: Vec<Mark> = serde_json::from_str(
            r#"[{"media":"a","from_s":1,"to_s":3},{"media":"a","from_s":5,"to_s":9,"label":"x","must":true,"take":true}]"#,
        )
        .unwrap();
        assert!(!marks[0].must && !marks[0].take);
        assert!(marks[1].must && marks[1].take);
    }
}
