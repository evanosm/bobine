//! Sous-titres calés sur les mots (perception, étape 1) : Bob demande, Rust construit. Chaque
//! sous-titre reprend les mots du transcript TELS QU'ILS SONT DITS, apparaît au premier mot et
//! disparaît au dernier (à l'image près), coupé aux fins de phrase, aux pauses et à une longueur
//! lisible. Calculé sur la séquence telle qu'elle sera (après coupes et passage en 9:16) : une
//! coupe qui retire un mot le retire du sous-titre.

use crate::caption_looks::{self, CaptionLook};
use crate::llm::ToolDef;
use crate::transcript::Word;
use editor_core::Flicks;
use editor_core::captions::{self, CaptionSource, CaptionWord, balance_lines};
use editor_core::command::{AddCaptions, CaptionItem, Command};
use editor_core::graphics::{BackgroundShape, BackgroundStyle, TextStylePatch};
use editor_core::ids::{MediaId, TrackId};
use editor_core::model::{Clip, Sequence, Vec2};
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

/// Nom de l'outil.
pub const ADD_CAPTIONS: &str = "add_captions";
/// Pause entre deux mots qui ouvre un nouveau sous-titre (secondes).
const PAUSE_S: f64 = 0.6;
/// Durée d'affichage la plus longue d'un sous-titre (secondes).
const MAX_SHOWN_S: f64 = 3.5;
/// Un trou plus court entre deux sous-titres est comblé (pas de clignotement).
const BRIDGE_S: f64 = 0.4;

/// Retouches du look, décrites en une phrase (une propriété de schéma par champ coûtait ~250
/// tokens à chaque demande).
const STYLE_FIELDS: &str = "Optional overrides: font, weight, size (% of height), color, \
    outline, box (#RRGGBB[AA] or none), active (spoken word: accent | single | dim = upcoming \
    words in active_color | none), active_color, y (block centre, % from top), words (max per \
    caption), uppercase, italic, spelling ({heard: written} for names the transcript got wrong).";

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: ADD_CAPTIONS.into(),
        description: format!(
            "Captions on the spoken words of the active sequence, timed on each word by \
            Bobine (new track). look: {} (default pill).",
            caption_looks::names().join(", ")
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string", "description": "Short, in the user's language."},
                "start_f": {"type": "integer", "description": "Sequence frames; default: start."},
                "end_f": {"type": "integer", "description": "Default: end of the sequence."},
                "look": {"type": "string"},
                "style": {"type": "object", "description": STYLE_FIELDS}
            },
            "required": ["label"]
        }),
    }
}

/// Un mot placé sur la timeline (flicks de la séquence), avec son média et son temps dans le
/// média.
#[derive(Debug, Clone, PartialEq)]
struct Placed {
    text: String,
    start: Flicks,
    end: Flicks,
    media: MediaId,
    source_start: Flicks,
    source_end: Flicks,
}

/// Un sous-titre : ses mots, le texte sur deux lignes au plus, début et fin sur la timeline.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    text: String,
    words: Vec<Placed>,
    start: Flicks,
    end: Flicks,
}

fn seconds(t: Flicks) -> f64 {
    t.0 as f64 / FLICKS_PER_SECOND as f64
}

fn flicks(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…'])
}

/// Clips média visibles de la séquence, un par groupe lié (la vidéo et son son ne donnent
/// qu'une fois leurs mots).
fn media_clips(sequence: &Sequence) -> Vec<&Clip> {
    let mut clips: Vec<&Clip> = Vec::new();
    for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
        let linked_known = clip.link.is_some() && clips.iter().any(|c| c.link == clip.link);
        if clip.media().is_some() && clip.enabled && !linked_known {
            clips.push(clip);
        }
    }
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

/// Les médias dont la séquence montre du son, dans l'ordre d'apparition, sans doublon : ceux
/// qu'il faut transcrire pour sous-titrer.
pub fn spoken_media(sequence: &Sequence, from: Flicks, to: Flicks) -> Vec<MediaId> {
    let mut out: Vec<MediaId> = Vec::new();
    for clip in media_clips(sequence) {
        let Some(media) = clip.media() else { continue };
        if clip.timeline_start < to && clip.end() > from && !out.contains(media) {
            out.push(media.clone());
        }
    }
    out
}

/// Les mots entendus sur la timeline dans `[from, to)`, dans l'ordre. Un mot n'est gardé que
/// s'il est entièrement dans la matière d'un clip (un mot coupé n'est pas sous-titré).
fn placed_words(
    sequence: &Sequence,
    from: Flicks,
    to: Flicks,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Vec<Placed> {
    let mut out = Vec::new();
    for clip in media_clips(sequence) {
        if clip.props.reversed {
            continue;
        }
        let Some(media) = clip.media() else { continue };
        let Some(list) = words(&media.0) else {
            continue;
        };
        let (material_from, material_to) = clip.material_range();
        for w in list {
            let (start, end) = (flicks(w.start), flicks(w.end));
            if start < material_from || end > material_to {
                continue;
            }
            let at = clip.timeline_start + clip.local_at_source(start);
            let until = clip.timeline_start + clip.local_at_source(end);
            // Un mot sans lettre ni chiffre (« - » des changements de voix de Whisper) ne fait pas
            // un sous-titre à lui seul (banc 0.8.3 : « - » affiché seul).
            if at >= from && until <= to && w.text.chars().any(char::is_alphanumeric) {
                out.push(Placed {
                    text: w.text.trim().to_string(),
                    start: at,
                    end: until,
                    media: media.clone(),
                    source_start: start,
                    source_end: end,
                });
            }
        }
    }
    out.sort_by_key(|w| w.start);
    out
}

/// Regroupe les mots en sous-titres de `max_chars` caractères au plus (sur 1 ou 2 lignes de
/// `line_chars`), coupés aux fins de phrase, aux pauses, aux changements de média et à
/// `MAX_SHOWN_S`.
fn group(
    words: &[Placed],
    max_chars: usize,
    line_chars: usize,
    max_words: Option<usize>,
) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut current: Vec<Placed> = Vec::new();
    let flush = |current: &mut Vec<Placed>, out: &mut Vec<Group>| {
        if let (Some(first), Some(last)) = (current.first(), current.last()) {
            let list: Vec<&str> = current.iter().map(|w| w.text.as_str()).collect();
            out.push(Group {
                text: balance_lines(&list, line_chars),
                start: first.start,
                end: last.end,
                words: current.clone(),
            });
        }
        current.clear();
    };
    for w in words {
        if let (Some(first), Some(last)) = (current.first(), current.last()) {
            let length: usize = current.iter().map(|p| p.text.chars().count() + 1).sum();
            let too_long = length + w.text.chars().count() > max_chars;
            let pause = seconds(w.start - last.end) > PAUSE_S;
            let shown = seconds(w.end - first.start) > MAX_SHOWN_S;
            // Un sous-titre ne passe jamais une coupe qui revient en arrière dans le média : sa
            // plage source s'inverserait et toute la pose serait refusée (essai 8 du 2026-12-03).
            let other_media = w.media != first.media || w.source_start < last.source_end;
            let full = max_words.is_some_and(|n| current.len() >= n);
            if ends_sentence(&last.text) || too_long || pause || shown || other_media || full {
                flush(&mut current, &mut out);
            }
        }
        current.push(w.clone());
    }
    flush(&mut current, &mut out);
    out
}

/// L'aspect par défaut des sous-titres de `sequence` : style et position (16:9 : en bas ; 9:16 :
/// au-dessus de la zone des boutons des réseaux, `safeZoneMargins` : 25 % du bas). Partagé par
/// « Générer » et l'import SRT/VTT.
pub fn default_look(sequence: &Sequence, uppercase: bool) -> (TextStylePatch, Vec2) {
    let vertical = sequence.height > sequence.width;
    let (w, h) = (sequence.width as f32, sequence.height as f32);
    let size = (h * if vertical { 0.035 } else { 0.045 }).round();
    let style = TextStylePatch {
        font_family: Some("Inter".into()),
        font_weight: Some(700),
        font_size: Some(size),
        max_width: Some((w * if vertical { 0.7 } else { 0.85 }).round()),
        uppercase: uppercase.then_some(true),
        background: Some(BackgroundStyle {
            enabled: true,
            color: "#000000B3".into(),
            shape: BackgroundShape::Pill,
            padding: (h * 0.01).round(),
            corner_radius: 0.0,
        }),
        ..TextStylePatch::default()
    };
    // Vertical : le bloc de deux lignes finit au-dessus de la zone sûre du bas (25 % de la
    // hauteur) ; large : à 5 % du bord.
    let position = Vec2 {
        x: 0.0,
        y: if vertical {
            (h * 0.23 - size * 1.2).round()
        } else {
            (h * 0.39).round()
        },
    };
    (style, position)
}

/// `default_look` sous la forme qu'attend `generate` (sans mise en valeur du mot actif).
pub fn plain_look(sequence: &Sequence, uppercase: bool) -> CaptionLook {
    let (style, position) = default_look(sequence, uppercase);
    CaptionLook {
        style,
        highlight: None,
        position,
        words: None,
    }
}

/// Les sous-titres de la séquence dans `[from, to)` (défaut : toute la séquence), prêts à
/// être posés : UNE commande `AddCaptions` (piste `track` créée au besoin). 16:9 : 2 lignes de
/// 36 caractères, en bas ; 9:16 : 2 lignes de 20, au-dessus de la zone des boutons des
/// réseaux (`safeZoneMargins` : 25 % du bas). `Err` : message pour le modèle ou l'utilisateur.
pub fn generate(
    sequence: &Sequence,
    range: Option<(Flicks, Flicks)>,
    look: &CaptionLook,
    track: &TrackId,
    name: &str,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<AddCaptions, String> {
    let fps = sequence.fps;
    let (from, to) = range.unwrap_or((Flicks::ZERO, sequence.duration()));
    let line_chars = captions::line_chars(sequence.width, sequence.height);
    let placed = placed_words(sequence, from, to, words);
    if placed.is_empty() {
        return Err(
            "no transcribed words in this range: transcribe the media first, or check \
            the range"
                .into(),
        );
    }
    let groups = group(
        &placed,
        line_chars * captions::MAX_LINES,
        line_chars,
        look.words,
    );
    let mut frames: Vec<(i64, i64)> = groups
        .iter()
        .map(|g| (g.start.to_frame_nearest(fps), g.end.to_frame_nearest(fps)))
        .collect();
    spread_starts(&mut frames);
    let bridge = (BRIDGE_S * fps.num as f64 / fps.den as f64).round() as i64;
    let mut items = Vec::new();
    for (n, group) in groups.iter().enumerate() {
        let (start, end) = frames[n];
        // Jusqu'au sous-titre suivant s'il arrive vite, jamais par-dessus.
        let next = frames.get(n + 1).map(|(s, _)| *s);
        let mut end = match next {
            Some(next) if next - end <= bridge => next,
            _ => end,
        };
        if let Some(next) = next {
            end = end.min(next);
        }
        let end = end.max(start + 1);
        let at = Flicks::from_frame(start, fps);
        let first = &group.words[0];
        let last = &group.words[group.words.len() - 1];
        items.push(CaptionItem {
            text: group.text.clone(),
            at,
            duration: Flicks::from_frame(end, fps) - at,
            caption: CaptionSource {
                media: Some(first.media.clone()),
                source_start: first.source_start,
                source_end: last.source_end,
                words: group
                    .words
                    .iter()
                    .map(|p| CaptionWord {
                        start: (p.start - at).max(Flicks::ZERO),
                        end: (p.end - at).max(Flicks::ZERO),
                    })
                    .collect(),
                highlight: look.highlight.clone(),
            },
        });
    }
    Ok(AddCaptions {
        track: track.clone(),
        name: Some(name.into()),
        id_prefix: id_prefix.into(),
        items,
        style: Some(look.style.clone()),
        position: Some(look.position),
    })
}

/// Deux groupes arrondis sur la même image (mot très court) se chevaucheraient : chaque début
/// (image) vient au moins une image après le précédent (banc 0.8.3, lignes de 16 caractères).
fn spread_starts(frames: &mut [(i64, i64)]) {
    for n in 1..frames.len() {
        let floor = frames[n - 1].0 + 1;
        if frames[n].0 < floor {
            frames[n].0 = floor;
            frames[n].1 = frames[n].1.max(floor + 1);
        }
    }
}

/// `style.spelling` : `{"entendu": "écrit"}`, les noms que le transcript écrit mal (« oui sûr »
/// pour la marque WeSur). Les mots entendus, tels que dits (un ou plusieurs), en tokens normalisés.
fn spelling_of(input: &Value) -> Vec<(Vec<String>, String)> {
    input
        .pointer("/style/spelling")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(heard, written)| {
                    let tokens: Vec<String> = heard.split_whitespace().map(token).collect();
                    let written = written.as_str()?.trim();
                    (!tokens.is_empty()
                        && tokens.iter().all(|t| !t.is_empty())
                        && !written.is_empty())
                    .then(|| (tokens, written.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Minuscules, sans ponctuation autour (comparaison des mots entendus).
fn token(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Les mots corrigés : une suite de mots entendus devient UN mot écrit, du début du premier à la
/// fin du dernier, ponctuation finale gardée (« oui sûr. » → « WeSur. »).
fn respell(words: Vec<Word>, spelling: &[(Vec<String>, String)]) -> Vec<Word> {
    if spelling.is_empty() {
        return words;
    }
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut i = 0;
    'words: while i < words.len() {
        for (heard, written) in spelling {
            let n = heard.len();
            let matches = i + n <= words.len()
                && words[i..i + n]
                    .iter()
                    .zip(heard)
                    .all(|(w, h)| token(&w.text) == *h);
            if matches {
                let last = &words[i + n - 1];
                let tail: String = last
                    .text
                    .trim_end()
                    .chars()
                    .rev()
                    .take_while(|c| !c.is_alphanumeric())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                out.push(Word {
                    text: format!("{written}{tail}"),
                    start: words[i].start,
                    end: last.end,
                    probability: words[i].probability,
                });
                i += n;
                continue 'words;
            }
        }
        out.push(words[i].clone());
        i += 1;
    }
    out
}

/// Les commandes de Bob : `AddCaptions` en JSON. `Err` : message pour le modèle.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<Vec<Value>, String> {
    let fps = sequence.fps;
    let frame = |key: &str| input.get(key).and_then(Value::as_i64);
    let from = frame("start_f").map_or(Flicks::ZERO, |f| Flicks::from_frame(f, fps));
    let to = frame("end_f").map_or(sequence.duration(), |f| Flicks::from_frame(f, fps));
    let look = caption_looks::from_input(input, sequence)?;
    let spelling = spelling_of(input);
    let respelled = |media: &str| words(media).map(|w| respell(w, &spelling));
    let command = generate(
        sequence,
        Some((from, to)),
        &look,
        &TrackId(format!("{id_prefix}-captions")),
        "Sous-titres",
        &format!("{id_prefix}-cap"),
        &respelled,
    )?;
    Ok(vec![
        serde_json::to_value(Command::AddCaptions(command)).map_err(|e| e.to_string())?,
    ])
}

/// Nombre de sous-titres des commandes de `build`.
pub fn count(commands: &[Value]) -> usize {
    commands
        .iter()
        .filter_map(|c| c["items"].as_array())
        .map(Vec::len)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(text: &str, start: f64, end: f64) -> Placed {
        Placed {
            text: text.into(),
            start: flicks(start),
            end: flicks(end),
            media: MediaId("m".into()),
            source_start: flicks(start),
            source_end: flicks(end),
        }
    }

    fn texts(groups: Vec<Group>) -> Vec<String> {
        groups.into_iter().map(|g| g.text).collect()
    }

    #[test]
    fn captions_split_on_sentences_pauses_and_length() {
        let words = vec![
            placed("Bonjour", 0.0, 0.4),
            placed("à", 0.45, 0.5),
            placed("tous.", 0.55, 0.9),
            placed("On", 1.0, 1.1),
            placed("commence", 1.15, 1.6),
            // Pause de 1 s : nouveau sous-titre.
            placed("maintenant", 2.6, 3.1),
        ];
        let groups = texts(group(&words, 72, 36, None));
        assert_eq!(groups, vec!["Bonjour à tous.", "On commence", "maintenant"]);
        // Lignes courtes (format vertical) : coupé avant de dépasser.
        let short = texts(group(&words[3..5], 8, 4, None));
        assert_eq!(short, vec!["On", "commence"]);
    }

    #[test]
    fn a_caption_never_spans_a_cut_back_to_an_earlier_moment_of_the_media() {
        // Deux clips bout à bout : le second montre un moment PLUS TÔT du même rush.
        let mut later = placed("quoi", 0.0, 0.3);
        later.source_start = flicks(20.0);
        later.source_end = flicks(20.3);
        let mut earlier = placed("Ce", 0.35, 0.5);
        earlier.source_start = flicks(5.0);
        earlier.source_end = flicks(5.15);
        let groups = group(&[later, earlier], 72, 36, None);
        assert_eq!(texts(groups.clone()), vec!["quoi", "Ce"]);
        assert!(
            groups
                .iter()
                .all(|g| g.words[0].source_start <= g.words[g.words.len() - 1].source_end)
        );
    }

    #[test]
    fn a_name_the_transcript_got_wrong_is_written_as_asked_with_its_timing() {
        let w = |text: &str, start: f64| Word {
            text: text.into(),
            start,
            end: start + 0.3,
            probability: 0.9,
        };
        let words = vec![
            w("créé", 0.0),
            w("Oui", 0.4),
            w("sûr.", 0.8),
            w("OuiSure", 1.5),
        ];
        let input = json!({"style": {"spelling": {"oui sûr": "WeSur", "ouisure": "WeSur"}}});
        let fixed = respell(words, &spelling_of(&input));
        let texts: Vec<&str> = fixed.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["créé", "WeSur.", "WeSur"]);
        assert_eq!((fixed[1].start, fixed[1].end), (0.4, 1.1));
        // Le look accepte la retouche.
        let sequence = editor_core::model::Project::new(
            editor_core::ids::ProjectId("p".into()),
            editor_core::ids::SequenceId("s".into()),
        )
        .active()
        .unwrap()
        .clone();
        assert!(caption_looks::from_input(&input, &sequence).is_ok());
    }

    #[test]
    fn captions_rounded_to_the_same_frame_never_start_together() {
        let mut frames = vec![(10, 10), (10, 12), (11, 20)];
        spread_starts(&mut frames);
        assert_eq!(frames, vec![(10, 10), (11, 12), (12, 20)]);
    }

    #[test]
    fn a_long_caption_is_balanced_on_two_lines() {
        let words = vec![
            placed("Aujourd'hui", 0.0, 0.5),
            placed("nous", 0.55, 0.7),
            placed("allons", 0.75, 1.0),
            placed("monter", 1.05, 1.4),
            placed("une", 1.45, 1.6),
            placed("vidéo", 1.65, 2.0),
        ];
        let groups = texts(group(&words, 40, 20, None));
        assert_eq!(groups, vec!["Aujourd'hui nous\nallons monter une vidéo"]);
        // Un look « mot à mot » coupe au nombre de mots.
        let short = texts(group(&words, 40, 20, Some(2)));
        assert_eq!(
            short,
            vec!["Aujourd'hui nous", "allons monter", "une vidéo"]
        );
    }
}
