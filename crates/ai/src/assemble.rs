//! `assemble` (perception, étape 1) : monter des passages d'un média bout à bout (teaser, best-of,
//! extrait) en PHRASES ENTIÈRES. Bob donne des plages approximatives (tirées du sommaire) ; Rust
//! recale chaque début sur le début de sa phrase et chaque fin sur la fin de la sienne, d'après
//! les mots du transcript, puis construit les commandes. Avant la vidéo (`start`, la vidéo reste
//! entière), dans une nouvelle séquence (`new_sequence`, l'original n'est pas touché) ou dans une
//! séquence PAR passage (`sequences`, 2026-12-01 : « 5 extraits TikTok » = 5 séquences).

use crate::llm::ToolDef;
use crate::look::parse_timecode;
use crate::transcript::{Word, ends_sentence};
use editor_core::command::{AddClip, Command, CreateSequence, EditMode};
use editor_core::ids::{ClipId, MediaId, SequenceId, TrackId};
use editor_core::model::{Sequence, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const ASSEMBLE: &str = "assemble";
/// Décalage le plus grand pour atteindre un bord de phrase (secondes) ; au-delà, bord de mot.
const MAX_SHIFT_S: f64 = 4.0;
/// Sans fin de phrase à `MAX_SHIFT_S` : jusqu'où chercher la suivante (secondes).
const FAR_SHIFT_S: f64 = 10.0;
/// Respiration gardée avant le premier mot et après le dernier (secondes), sans mordre sur le
/// mot voisin.
pub(crate) const LEAD_S: f64 = 0.08;
pub(crate) const TAIL_S: f64 = 0.12;
/// Silence gardé après la dernière phrase d'un montage (secondes) : la vidéo ne s'arrête pas
/// sur le dernier mot.
const END_HOLD_S: f64 = 0.4;
/// Une phrase qui en prolonge une autre (« Donc… ») commence moins de 0,6 s après elle ; au-delà,
/// c'est une pause : l'idée est finie.
const THOUGHT_GAP_S: f64 = 0.6;
/// Un passage raccourci pour tenir la durée demandée garde au moins ça (secondes).
const MIN_PASSAGE_S: f64 = 3.0;
/// En dessous, la fin transcrite d'un mot est invraisemblable (fin DTW trop tôt) (secondes).
const PLAUSIBLE_WORD_S: f64 = 0.15;

/// Fin d'un mot pour couper : sa fin transcrite, recalée sur la voix par la VAD ; la durée
/// plancher de `silences::spoken_end` seulement pour un mot trop court pour être vrai. Le plancher
/// partout laissait 0,4 s de silence à chaque fin de phrase (essai 10 du 2026-12-03, mesuré sur
/// le son exporté : la voix s'arrête à la fin transcrite).
pub(crate) fn said_end(words: &[Word], i: usize) -> f64 {
    let word = &words[i];
    if word.end - word.start >= PLAUSIBLE_WORD_S {
        word.end
    } else {
        crate::silences::spoken_end(words, i)
    }
}

pub fn tool_definition() -> ToolDef {
    let range = json!({
        "type": ["array", "object"],
        "description": "[start, end) or {media, from, to}: MEDIA frames (`media_f`, as in the outline and transcript) or timecodes."
    });
    ToolDef {
        name: ASSEMBLE.into(),
        description: "Passages end to end, snapped by Bobine to whole sentences (approximate \
            bounds are enough); `{media, from, to}` items mix several rushes. `place`: `start` (before the video, kept whole), \
            `new_sequence`, or `sequences` (one new sequence per passage: separate clips). `commands` \
            are applied after (e.g. 9:16), in each new sequence."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string", "description": "Short, in the user's language."},
                "media": {"type": "string"},
                "passages": {"type": "array", "items": range},
                "place": {"type": "string", "enum": ["start", "new_sequence", "sequences"]},
                "captions": {"description": "true or {look, style} as in add_captions."},
                "max_s": {"type": "number", "description": "Asked length (\"45 s max\"): Bobine trims to fit."},
                "keep_failed": {"type": "boolean", "description": "Bloopers or making-of: keep the takes the dossier marks failed or off-script (left out by default)."},
                "commands": {"type": "array", "items": {"type": "object"},
                    "description": "Extra commands, same format as in propose_transaction."}
            },
            "required": ["label", "media", "passages", "place"]
        }),
    }
}

/// Un mot qui ouvre une phrase en prolongeant la précédente (l'idée n'est pas finie).
pub fn continues(word: &str) -> bool {
    let word = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    matches!(
        word.as_str(),
        "donc"
            | "et"
            | "mais"
            | "parce"
            | "car"
            | "puis"
            | "sauf"
            | "ensuite"
            | "so"
            | "and"
            | "but"
            | "because"
            | "then"
    )
}

/// `[start, end)` (secondes du média) recalé sur des phrases entières : le début remonte au
/// début de sa phrase (ou avance à la suivante), la fin va au bout de la sienne (ou recule à la
/// précédente), à `MAX_SHIFT_S` au plus ; sinon sur le bord du mot. Avec une respiration.
pub fn sentence_bounds(words: &[Word], start: f64, end: f64) -> (f64, f64) {
    if words.is_empty() {
        return (start, end);
    }
    let opens = |i: usize| i == 0 || ends_sentence(&words[i - 1].text);
    // Premier mot qui finit après `start`, dernier mot qui commence avant `end`.
    let first = words
        .partition_point(|w| w.end <= start)
        .min(words.len() - 1);
    let last = words
        .partition_point(|w| w.start < end)
        .saturating_sub(1)
        .max(first);
    let back = (0..=first).rev().find(|&i| opens(i));
    let ahead = (first..=last).find(|&i| opens(i));
    let from = match (back, ahead) {
        (Some(i), _) if words[first].start - words[i].start <= MAX_SHIFT_S => i,
        (_, Some(i)) if words[i].start - start <= MAX_SHIFT_S => i,
        _ => first,
    };
    // Fin d'une pensée : une fin de phrase que la suivante ne prolonge pas tout de suite
    // (« Donc… », « Et… » dit dans la foulée) ; à défaut, une fin de phrase.
    let thought = |i: usize| {
        ends_sentence(&words[i].text)
            && !words
                .get(i + 1)
                .is_some_and(|w| continues(&w.text) && w.start - words[i].end < THOUGHT_GAP_S)
    };
    let sentence = |i: usize| ends_sentence(&words[i].text);
    let pick = |closes: &dyn Fn(usize) -> bool| {
        let forth = (last..words.len()).find(|&i| closes(i));
        let before = (from..=last).rev().find(|&i| closes(i));
        match (forth, before) {
            (Some(i), _) if words[i].end - words[last].end <= MAX_SHIFT_S => Some(i),
            (_, Some(i)) if end - words[i].end <= MAX_SHIFT_S => Some(i),
            _ => None,
        }
    };
    // Aucune fin de phrase à `MAX_SHIFT_S` : la plus proche jusqu'à `FAR_SHIFT_S` après, sinon
    // la dernière du passage. Jamais une fin en pleine phrase (banc 0.8.3 : « Est-ce qu'il est
    // sécurisé » sans fin).
    let relaxed = |closes: &dyn Fn(usize) -> bool| {
        let forth = (last..words.len()).find(|&i| closes(i));
        let before = (from..=last).rev().find(|&i| closes(i));
        match (forth, before) {
            (Some(i), _) if words[i].end - words[last].end <= FAR_SHIFT_S => Some(i),
            (_, Some(i)) if words[i].end - words[from].start >= MIN_PASSAGE_S => Some(i),
            _ => None,
        }
    };
    let to = pick(&thought)
        .or_else(|| pick(&sentence))
        .or_else(|| relaxed(&sentence))
        .unwrap_or(last);
    let previous_end = from.checked_sub(1).map_or(0.0, |i| words[i].end);
    let next_start = words.get(to + 1).map_or(f64::MAX, |w| w.start);
    // Des mots qui se chevauchent dans le transcript (deux voix) ne font jamais commencer ni
    // finir le passage DANS son premier ou son dernier mot.
    (
        (words[from].start - LEAD_S)
            .max(previous_end)
            .min(words[from].start)
            .max(0.0),
        (said_end(words, to) + TAIL_S)
            .min(next_start)
            .max(words[to].end),
    )
}

/// Les passages sans les prises abandonnées des rushes bruts (`retakes::find_all`) : un passage
/// tout entier dans une prise ratée devient la prise gardée (la même phrase, réussie) ; un passage
/// qui en chevauche une la perd (coupé en deux au besoin). Jamais une prise ratée à l'image
/// (banc du 2026-12-01 : « la même prise deux fois », « prise ratée conservée »).
pub fn without_failed_takes(words: &[Word], bounds: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut fillers = crate::silences::default_hesitations("fr");
    fillers.extend(crate::silences::default_hesitations("en"));
    let takes = crate::retakes::find_all(words, &fillers);
    if takes.is_empty() {
        return bounds.to_vec();
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    for &(from, to) in bounds {
        if let Some(t) = takes
            .iter()
            .find(|t| from >= t.removed.start - 1e-6 && to <= t.removed.end + 1e-6)
        {
            let kept = sentence_bounds(words, t.kept.start, t.kept.end);
            if !out.contains(&kept) {
                out.push(kept);
            }
            continue;
        }
        let mut pieces = vec![(from, to)];
        for t in &takes {
            let (a, b) = (t.removed.start, t.removed.end);
            pieces = pieces
                .into_iter()
                .flat_map(|(s, e)| {
                    if b <= s || a >= e {
                        vec![(s, e)]
                    } else {
                        [(s, a), (b, e)]
                            .into_iter()
                            .filter(|(x, y)| y - x >= MIN_PASSAGE_S)
                            .collect()
                    }
                })
                .collect();
        }
        out.extend(pieces);
    }
    out
}

/// Les passages sans les mots doublés (« C'est C'est un comparateur ») : le premier des deux part,
/// le passage est coupé juste avant lui et reprend au second (banc du 2026-12-01 : bégaiement
/// gardé dans une prise jugée bonne).
pub fn without_stutters(words: &[Word], bounds: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let token = |w: &Word| {
        w.text
            .trim()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let mut out = Vec::new();
    for &(from, to) in bounds {
        let inside: Vec<usize> = (0..words.len())
            .filter(|&i| words[i].start >= from - 1e-6 && words[i].end <= to + 1e-6)
            .collect();
        let mut start = from;
        for pair in inside.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let t = token(&words[a]);
            if t.chars().count() >= 2 && t == token(&words[b]) {
                // Jusqu'au début du mot doublé, puis à partir du second.
                if words[a].start - start > 0.15 {
                    out.push((start, words[a].start));
                }
                start = words[b].start - 0.03;
            }
        }
        out.push((start, to));
    }
    out
}

/// Un passage ne finit jamais sur le début d'une phrase suivante laissée en plan (« … bon
/// choix. Et oui, c' », « … partenaires. Et si tu as une », essai 9 du 2026-12-03) : au plus
/// `DANGLING_WORDS` mots après la dernière
/// fin de phrase, et aucun ne finit la phrase, sont retirés. Sans fin de phrase, rien ne bouge.
const DANGLING_WORDS: usize = 6;

pub fn without_dangling_tail(words: &[Word], from: f64, to: f64) -> f64 {
    let inside: Vec<usize> = (0..words.len())
        .filter(|&i| words[i].start >= from - 1e-6 && words[i].end <= to + 1e-6)
        .collect();
    let Some(&last) = inside.last() else {
        return to;
    };
    if ends_sentence(&words[last].text) {
        return to;
    }
    let Some(close) = inside
        .iter()
        .rev()
        .find(|&&i| ends_sentence(&words[i].text))
    else {
        return to;
    };
    if last - close > DANGLING_WORDS {
        return to;
    }
    (said_end(words, *close) + TAIL_S).min(words[close + 1].start)
}
/// Un blanc plus long entre deux mots d'un passage est retiré (secondes).
const BLANK_S: f64 = 0.25;
/// Gardé après le mot qui précède un blanc retiré, et avant celui qui le suit (secondes).
const BLANK_TAIL_S: f64 = 0.08;
const BLANK_LEAD_S: f64 = 0.05;

/// Mots d'hésitation retirés des passages (essai 7 du 2026-12-03 : un « euh… » gardé en clip).
const FILLERS: [&str; 8] = ["euh", "heu", "hum", "bah", "ben", "uh", "um", "erm"];

fn is_filler(word: &Word) -> bool {
    let bare = word
        .text
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    FILLERS.contains(&bare.as_str())
}

/// Les passages sans leurs blancs internes de plus de `BLANK_S` ni leurs « euh » : chaque blanc
/// coupe le passage en deux, avec une respiration de chaque côté. Un « euh » au bord du passage
/// le raccourcit ; sinon les bords ne bougent pas.
pub fn without_blanks(words: &[Word], bounds: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(from, to) in bounds {
        let all: Vec<usize> = (0..words.len())
            .filter(|&i| words[i].start >= from - 1e-6 && words[i].end <= to + 1e-6)
            .collect();
        let inside: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&i| !is_filler(&words[i]))
            .collect();
        let (Some(&first), Some(&last)) = (inside.first(), inside.last()) else {
            // Rien que des « euh » : le passage disparaît ; sans mot, il reste tel quel.
            if all.is_empty() {
                out.push((from, to));
            }
            continue;
        };
        let mut start = if all[0] == first {
            from
        } else {
            (words[first].start - BLANK_LEAD_S).max(words[first - 1].end)
        };
        let end = if all[all.len() - 1] == last {
            to
        } else {
            (said_end(words, last) + BLANK_TAIL_S).min(words[last + 1].start)
        };
        for pair in inside.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let said = said_end(words, a);
            if words[b].start - said > BLANK_S {
                // Jamais jusqu'au mot voisin du média (une hésitation retirée).
                out.push((start, (said + BLANK_TAIL_S).min(words[a + 1].start)));
                start = (words[b].start - BLANK_LEAD_S).max(words[b - 1].end);
            }
        }
        out.push((start, end));
    }
    out
}
/// Ramène la durée totale des passages (`[début, fin)` en secondes du média) sous `max`
/// secondes (« 45 s maximum ») : la fin du passage le plus tardif possible recule sur une fin de
/// phrase antérieure, en gardant 3 s au moins par passage. `Err` : message pour le modèle.
pub fn fit_to(words: &[Word], bounds: &mut [(f64, f64)], max: f64) -> Result<(), String> {
    let total = |b: &[(f64, f64)]| b.iter().map(|(f, t)| t - f).sum::<f64>();
    let over = total(bounds) - max;
    if over <= 0.0 {
        return Ok(());
    }
    // Du dernier passage au premier : la fin de phrase la plus tardive qui suffit.
    for n in (0..bounds.len()).rev() {
        let (from, to) = bounds[n];
        let cut = words
            .iter()
            .enumerate()
            .filter(|(i, w)| {
                ends_sentence(&w.text)
                    && w.end > from + MIN_PASSAGE_S
                    && said_end(words, *i) + TAIL_S <= to - over
            })
            .map(|(i, _)| {
                let next = words.get(i + 1).map_or(f64::MAX, |n| n.start);
                (said_end(words, i) + TAIL_S).min(next)
            })
            .next_back();
        if let Some(end) = cut {
            bounds[n].1 = end;
            return Ok(());
        }
    }
    Err(format!(
        "the passages last {:.1} s once snapped to whole sentences, over `max_s` {max} s, and no \
        sentence end inside them brings them under it: pick shorter or fewer passages",
        total(bounds)
    ))
}

/// Une borne : images du média (entier) ou timecode.
pub fn media_seconds(value: &Value, fps: Rational) -> Result<f64, String> {
    let frame = match (value.as_i64(), value.as_str()) {
        (Some(n), _) => n,
        (None, Some(text)) => parse_timecode(text, fps)?,
        _ => {
            return Err(format!(
                "invalid bound `{value}`: a frame number or a timecode"
            ));
        }
    };
    Ok(Flicks::from_frame(frame, fps).0 as f64 / FLICKS_PER_SECOND as f64)
}

/// Mots qui n'ouvrent pas une vidéo quand ils sont dits seuls avant une pause.
const OPENING_FILLERS: [&str; 10] = [
    "ok", "okay", "bon", "alors", "euh", "bah", "ben", "voilà", "so", "um",
];
/// Une ouverture ne se juge que sur ses premiers mots.
const OPENING_WORDS: usize = 4;

/// Le début de la vraie première phrase entre `start` et `end`. Saute, dans les
/// `OPENING_WORDS` premiers mots, tout ce qui précède une phrase lâchée puis reprise : une
/// hésitation, un mot de remplissage seul (« Ok. », « Bon, »), ou un bout de phrase inachevé
/// suivi d'une hésitation (essai 7 du 2026-12-03 : « Du coup, je disais, euh… » en tête).
/// Règle sans liste de tournures : valable quelle que soit la phrase.
/// `None` : le morceau n'est fait que de ça.
fn opening_after_fillers(words: &[Word], start: f64, end: f64) -> Option<f64> {
    let inside: Vec<&Word> = words
        .iter()
        .filter(|w| w.start >= start - 0.05 && w.end <= end + 0.05)
        .collect();
    let bare = |w: &Word| {
        w.text
            .trim()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let mut cut = None;
    for (i, word) in inside.iter().enumerate().take(OPENING_WORDS) {
        let next = inside.get(i + 1);
        let pause = next.map_or(f64::MAX, |n| n.start - word.end);
        let alone = ends_sentence(&word.text) || pause >= 0.3;
        // Phrase lâchée : dans le MÉDIA (l'hésitation a pu être retirée du morceau), le mot est
        // suivi d'hésitations puis d'un blanc avant la reprise. Un « euh » dit dans la foulée
        // (« on compare euh les offres ») ne lâche rien.
        let after: Vec<&Word> = words
            .iter()
            .filter(|w| w.start >= word.end - 1e-6)
            .take_while(|w| is_filler(w))
            .collect();
        let resumes = words
            .iter()
            .find(|w| w.start >= word.end - 1e-6 && !is_filler(w));
        let dropped = !ends_sentence(&word.text)
            && after
                .last()
                .zip(resumes)
                .is_some_and(|(f, n)| n.start - f.end > BLANK_S);
        let leading = i == 0 && is_filler(word);
        if leading || (OPENING_FILLERS.contains(&bare(word).as_str()) && alone) || dropped {
            cut = Some(i);
        }
    }
    let Some(i) = cut else {
        return Some(start);
    };
    // On rouvre sur le premier mot qui n'est pas une hésitation.
    let j = (i + 1..inside.len()).find(|&j| !is_filler(inside[j]))?;
    Some((inside[j].start - LEAD_S).max(inside[j - 1].end))
}

/// Le libellé, les commandes et le résumé pour le modèle. `Err` : message pour le modèle.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<(String, Vec<Value>, String), String> {
    build_voiced(sequence, input, id_prefix, words, &|_| None)
}

/// Le volume de la voix d'un média, quand l'hôte sait le mesurer.
pub type VoiceOf<'a> = dyn Fn(&str) -> Option<std::sync::Arc<crate::voice::Loudness>> + 'a;

/// `build`, avec les coupes calées sur la voix réelle (`voice`) : chaque morceau ne garde que la
/// parole, sans les pauses (méthode du dérush validé par l'utilisateur le 2026-12-03).
pub fn build_voiced(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
    voice: &VoiceOf<'_>,
) -> Result<(String, Vec<Value>, String), String> {
    let fps = sequence.fps;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .ok_or("missing string `label`")?
        .to_string();
    // Média par défaut des passages `[début, fin]` ; un passage `{media, from, to}` prend le sien
    // (Bob v2 : les lignes du dossier viennent de plusieurs rushes).
    let default_media = input.get("media").and_then(Value::as_str);
    let place = input
        .get("place")
        .and_then(Value::as_str)
        .unwrap_or("start");
    let list = input
        .get("passages")
        .and_then(Value::as_array)
        .filter(|p| !p.is_empty())
        .ok_or("missing non-empty array `passages`")?;
    let mut spoken_of: std::collections::HashMap<String, Vec<Word>> = Default::default();
    let mut bounds: Vec<(String, f64, f64)> = Vec::new();
    for item in list {
        let (media, a, b) = match item {
            Value::Array(pair) if pair.len() == 2 => (
                default_media.ok_or("missing string `media` (or give `{media, from, to}`)")?,
                &pair[0],
                &pair[1],
            ),
            Value::Object(o) => (
                o.get("media")
                    .and_then(Value::as_str)
                    .or(default_media)
                    .ok_or_else(|| format!("passage `{item}` names no `media`"))?,
                o.get("from").unwrap_or(&Value::Null),
                o.get("to").unwrap_or(&Value::Null),
            ),
            _ => {
                return Err(format!(
                    "invalid passage `{item}`: [start, end] or {{media, from, to}}"
                ));
            }
        };
        let (start, end) = (media_seconds(a, fps)?, media_seconds(b, fps)?);
        if end <= start {
            return Err(format!("empty passage `{item}`: end must be after start"));
        }
        let spoken = spoken_of
            .entry(media.to_string())
            .or_insert_with(|| words(media).unwrap_or_default());
        // `exact` (lignes du dossier, Bob v2) : déjà bornées sur leurs mots et choisies parmi les
        // prises ; ni recalage sur la phrase (il débordait sur la ligne suivante : « c'est C'est »)
        // ni remplacement de prise.
        if item.get("exact").and_then(Value::as_bool) == Some(true) {
            let previous = bounds
                .last()
                .filter(|(m, _, _)| m == media)
                .map(|(_, _, t)| *t);
            let from = previous.map_or(start, |t| start.max(t));
            if end - from > 0.2 {
                bounds.push((media.to_string(), from, end));
            }
            continue;
        }
        let (from, to) = sentence_bounds(spoken, start, end);
        for (f, t) in without_failed_takes(spoken, &[(from, to)]) {
            bounds.push((media.to_string(), f, t));
        }
    }
    // Tous les passages écartés (trop courts, chevauchants, prises ratées) : une erreur pour Bob,
    // jamais un plantage (banc du 2026-12-01).
    if bounds.is_empty() {
        return Err(
            "no passage left once overlaps, failed takes and too-short lines are \
            removed: pick longer passages or other lines"
                .into(),
        );
    }
    if let Some(max) = input.get("max_s").and_then(Value::as_f64) {
        // La durée tenue par Rust : un seul média (les fins de phrase se cherchent dans SES mots).
        let single = bounds.iter().all(|(m, _, _)| *m == bounds[0].0);
        if single {
            let media = bounds[0].0.clone();
            let mut pairs: Vec<(f64, f64)> = bounds.iter().map(|(_, f, t)| (*f, *t)).collect();
            fit_to(&spoken_of[&media], &mut pairs, max)?;
            bounds = pairs
                .into_iter()
                .map(|(f, t)| (media.clone(), f, t))
                .collect();
        }
    }
    // Les blancs DANS chaque passage sont retirés (vidéos courtes : presque aucun blanc ; banc du
    // 2026-12-01 : « longue phase de silence non coupée »).
    let mut passages: Vec<(String, Flicks, i64)> = Vec::new();
    let mut placed: Vec<(String, f64, f64)> = Vec::new();
    for (n, (media, from, to)) in bounds.iter().enumerate() {
        // Le passage suivant reprend juste après dans le même média : la phrase continue.
        let continued = bounds
            .get(n + 1)
            .is_some_and(|(m, next, _)| m == media && (next - to).abs() < 0.5);
        let to = &if continued {
            *to
        } else {
            without_dangling_tail(&spoken_of[media], *from, *to)
        };
        let unstuttered = without_stutters(&spoken_of[media], &[(*from, *to)]);
        // Sur la voix réelle quand on la mesure : seuil pris sur tout le passage (stable), puis
        // chaque morceau ne garde que la parole.
        let loudness = voice(media);
        let threshold = loudness.as_ref().and_then(|l| l.threshold(*from, *to));
        // Avec la voix mesurée, SEULEMENT elle : les « blancs » du transcript sont faux (mots de
        // 0,05 s) et coupaient les phrases en morceaux (essai 15 du 2026-12-03 : « mal coupé »,
        // le dérush validé ne coupait que sur le son).
        let pieces: Vec<(f64, f64)> = match (&loudness, threshold) {
            (Some(l), Some(th)) => unstuttered
                .iter()
                .flat_map(|&(f, t)| l.speech_parts(f, t, th))
                .collect(),
            _ => without_blanks(&spoken_of[media], &unstuttered),
        };
        for (f, t) in pieces {
            // Un morceau de moins de 0,3 s (« ? » seul) passerait en un éclair : écarté.
            if t - f < 0.3 {
                continue;
            }
            // Un morceau déjà posé pour plus de sa moitié (passages qui se chevauchent, phrase
            // remplacée par la même prise) n'est jamais dit deux fois (essai 8 du 2026-12-03).
            let shared = |(m, a, b): &(String, f64, f64)| {
                if m == media {
                    (t.min(*b) - f.max(*a)).max(0.0)
                } else {
                    0.0
                }
            };
            if placed.iter().map(shared).sum::<f64>() > (t - f) / 2.0 {
                continue;
            }
            placed.push((media.clone(), f, t));
            let first = Flicks((f * FLICKS_PER_SECOND as f64).round() as i64);
            let frames = ((t - f) * fps.num as f64 / fps.den as f64).round().max(1.0) as i64;
            passages.push((media.clone(), first, frames));
        }
    }
    // Un montage ne s'ouvre pas sur « Ok. » ou « Bon, » suivi d'une pause (essai 5 du 2026-12-02),
    // ni sur « Du coup, je disais » (essai 7) : un premier morceau qui n'a rien d'autre part.
    while let Some((media, first, frames)) = passages.first_mut() {
        let spoken = &spoken_of[media.as_str()];
        let start = first.0 as f64 / FLICKS_PER_SECOND as f64;
        let end = start + *frames as f64 * fps.den as f64 / fps.num as f64;
        let Some(opening) = opening_after_fillers(spoken, start, end) else {
            if passages.len() > 1 {
                passages.remove(0);
                continue;
            }
            break;
        };
        if opening > start {
            let cut = ((opening - start) * fps.num as f64 / fps.den as f64).round() as i64;
            if cut < *frames {
                *first = Flicks(first.0 + Flicks::from_frame(cut, fps).0);
                *frames -= cut;
            }
        }
        break;
    }
    // Là où le montage se termine (dernier passage d'une nouvelle séquence, chaque passage d'une
    // séquence à lui), la dernière phrase garde une respiration (essai 4 du 2026-12-02 : « fin
    // abrupte »), jamais jusqu'au mot suivant du média. Pas avant la vidéo (`start`) : elle suit.
    let ending = match place {
        "sequences" => 0..passages.len(),
        "start" => 0..0,
        _ => passages.len().saturating_sub(1)..passages.len(),
    };
    for (media, first, frames) in &mut passages[ending] {
        let spoken = &spoken_of[media.as_str()];
        let start = first.0 as f64 / FLICKS_PER_SECOND as f64;
        let end = start + *frames as f64 * fps.den as f64 / fps.num as f64;
        let room = spoken
            .iter()
            .find(|w| w.start >= end)
            .map_or(END_HOLD_S, |w| (w.start - end - 0.05).max(0.0));
        *frames += (END_HOLD_S.min(room) * fps.num as f64 / fps.den as f64).round() as i64;
    }
    let media = bounds[0].0.clone();
    let mut lines = Vec::new();
    for (passage_media, from, to) in bounds {
        let (from, to) = (from, to);
        let spoken = &spoken_of[&passage_media];
        let frames = ((to - from) * fps.num as f64 / fps.den as f64)
            .round()
            .max(1.0) as i64;
        let quote = |a: f64, b: f64| {
            spoken
                .iter()
                .filter(|w| w.start >= a - 1e-6 && w.end <= b + 1e-6)
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let text = quote(from, to);
        let shown: String = if text.chars().count() > 90 {
            let words: Vec<&str> = text.split_whitespace().collect();
            format!(
                "{} … {}",
                words.iter().take(6).copied().collect::<Vec<_>>().join(" "),
                words[words.len().saturating_sub(6)..].join(" ")
            )
        } else {
            text
        };
        lines.push(format!(
            "- {:.1}-{:.1} s ({frames} frames): «{shown}»",
            from, to
        ));
    }
    let extra: Vec<Value> = input
        .get("commands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total: i64 = passages.iter().map(|(_, _, frames)| frames).sum();
    let summary = format!(
        "Passages snapped to whole sentences ({} frames in all, {:.1} s):\n{}",
        total,
        total as f64 * fps.den as f64 / fps.num as f64,
        lines.join("\n")
    );
    if place == "sequences" {
        // Une séquence par passage (chacune devient active à sa création : ses commandes et
        // celles de Bob la visent), au format de la séquence active.
        let mut values = Vec::new();
        for (n, (passage_media, source_in, frames)) in passages.iter().enumerate() {
            let id = SequenceId(format!("{id_prefix}-seq{n}"));
            let group = [
                Command::CreateSequence(CreateSequence {
                    id: id.clone(),
                    name: format!("{label} {}", n + 1),
                    width: Some(sequence.width),
                    height: Some(sequence.height),
                    fps: Some(fps),
                }),
                Command::AddClip(AddClip {
                    id: ClipId(format!("{id_prefix}-as.{n}")),
                    media: MediaId(passage_media.to_string()),
                    track: TrackId(id.derive("v1").0),
                    at: Flicks::ZERO,
                    source_in: Some(*source_in),
                    duration: Some(Flicks::from_frame(*frames, fps)),
                    mode: Some(EditMode::Insert),
                }),
            ];
            for command in group {
                values.push(serde_json::to_value(command).map_err(|e| e.to_string())?);
            }
            values.extend(extra.iter().cloned());
        }
        let summary = format!(
            "{} new sequence(s), one per passage. {summary}",
            passages.len()
        );
        return Ok((label, values, summary));
    }
    let mut commands: Vec<Command> = Vec::new();
    let track = match place {
        "start" => sequence
            .tracks
            .iter()
            .find(|t| {
                t.kind == TrackKind::Video
                    && t.clips
                        .iter()
                        .any(|c| c.media().is_some_and(|m| m.0 == media))
            })
            .or_else(|| sequence.tracks.iter().find(|t| t.kind == TrackKind::Video))
            .map(|t| t.id.clone())
            .ok_or("no video track in the active sequence")?,
        "new_sequence" => {
            let id = SequenceId(format!("{id_prefix}-seq"));
            commands.push(Command::CreateSequence(CreateSequence {
                id: id.clone(),
                name: label.clone(),
                width: Some(sequence.width),
                height: Some(sequence.height),
                fps: Some(fps),
            }));
            TrackId(id.derive("v1").0)
        }
        other => {
            return Err(format!(
                "unknown place `{other}`: `start`, `new_sequence` or `sequences`"
            ));
        }
    };
    let mut at = 0i64;
    for (n, (passage_media, source_in, frames)) in passages.iter().enumerate() {
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("{id_prefix}-as.{n}")),
            media: MediaId(passage_media.to_string()),
            track: track.clone(),
            at: Flicks::from_frame(at, fps),
            source_in: Some(*source_in),
            duration: Some(Flicks::from_frame(*frames, fps)),
            mode: Some(EditMode::Insert),
        }));
        at += frames;
    }
    let mut values = commands
        .into_iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    values.extend(extra);
    Ok((label, values, summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end: start + 0.4,
            probability: 1.0,
        }
    }

    fn sample() -> Vec<Word> {
        vec![
            w("Bonjour.", 0.0),
            w("Les", 1.0),
            w("puces", 1.5),
            w("coûtent", 2.0),
            w("cher.", 2.5),
            w("Et", 4.0),
            w("ensuite", 4.5),
            w("on", 5.0),
            w("parle.", 5.5),
        ]
    }

    #[test]
    fn an_edit_never_opens_on_a_lone_ok_or_a_filler() {
        let words = vec![
            w("Ok.", 0.0),
            w("Bon,", 0.6),
            w("L'assurance,", 1.4),
            w("c'est", 1.9),
            w("utile.", 2.4),
        ];
        // « Ok. » finit une phrase, « Bon, » précède une pause de 0,4 s : on ouvre sur « L'assurance ».
        assert!((opening_after_fillers(&words, 0.0, 3.0).unwrap() - 1.32).abs() < 1e-9);
        // « Bon » dit dans la foulée de la phrase reste.
        let flowing = vec![w("Bon", 0.0), w("on", 0.45), w("commence.", 0.9)];
        assert_eq!(opening_after_fillers(&flowing, 0.0, 1.5), Some(0.0));
    }

    #[test]
    fn an_edit_never_opens_on_a_phrase_dropped_for_a_hesitation() {
        // Une phrase lâchée sur une hésitation puis reprise, quels que soient ses mots.
        let words = vec![
            w("Anyway,", 0.0),
            w("as", 0.45),
            w("I", 0.9),
            w("said,", 1.35),
            w("uh...", 1.8),
            w("Insurance", 2.6),
            w("matters.", 3.05),
        ];
        assert!((opening_after_fillers(&words, 0.0, 3.5).unwrap() - 2.52).abs() < 1e-9);
        // Le morceau d'avant l'hésitation, seul (blanc retiré) : rien à garder.
        assert_eq!(opening_after_fillers(&words, 0.0, 1.75), None);
        // Une phrase qui commence franchement reste entière, même suivie d'une pause.
        let clean = vec![w("Insurance,", 0.0), w("really", 1.0), w("matters.", 1.45)];
        assert_eq!(opening_after_fillers(&clean, 0.0, 1.9), Some(0.0));
    }

    #[test]
    fn a_passage_never_ends_on_the_start_of_a_next_sentence_left_hanging() {
        let words = vec![
            w("Choisis", 0.0),
            w("bien.", 0.45),
            w("Et", 1.5),
            w("oui,", 1.95),
            w("c'", 2.4),
        ];
        let to = without_dangling_tail(&words, 0.0, 2.8);
        assert!(to < 1.5 && to > 0.85, "{to}");
        // Une phrase finie, ou un passage sans fin de phrase, ne bouge pas.
        assert_eq!(without_dangling_tail(&words, 0.0, 0.9), 0.9);
        assert_eq!(without_dangling_tail(&words[2..], 1.5, 2.8), 2.8);
    }

    #[test]
    fn hesitations_inside_a_passage_are_removed() {
        let words = vec![
            w("Euh", 0.0),
            w("on", 0.45),
            w("compare", 0.9),
            w("euh", 1.35),
            w("les", 1.8),
            w("offres.", 2.25),
        ];
        let parts = without_blanks(&words, &[(0.0, 2.7)]);
        // Le « euh » de tête raccourcit le passage, celui du milieu le coupe en deux.
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!((parts[0].0 - 0.4).abs() < 1e-9, "{parts:?}");
        assert!(parts[0].1 <= 1.35 && parts[1].0 >= 1.75, "{parts:?}");
        assert_eq!(parts[1].1, 2.7);
    }

    #[test]
    fn a_passage_grows_to_the_whole_sentences_it_touches() {
        // Bob vise « puces coûtent » : on garde « Les puces coûtent cher. ».
        let (from, to) = sentence_bounds(&sample(), 1.6, 2.2);
        assert!((from - 0.92).abs() < 1e-9, "{from}");
        assert!((to - 3.02).abs() < 1e-9, "{to}");
    }

    #[test]
    fn a_passage_does_not_stop_before_a_sentence_that_carries_on_the_idea() {
        // « …cher. Donc ça coûte. » : « Donc » suit dans la foulée, l'idée n'est pas finie.
        let words = vec![
            w("Les", 1.0),
            w("puces", 1.5),
            w("coûtent", 2.0),
            w("cher.", 2.5),
            w("Donc", 3.0),
            w("ça", 3.5),
            w("coûte.", 4.0),
            w("Voilà.", 6.0),
        ];
        let (_, to) = sentence_bounds(&words, 1.0, 2.8);
        assert!((to - 4.52).abs() < 1e-9, "{to}");
    }

    #[test]
    fn passages_are_trimmed_on_a_sentence_end_to_fit_the_asked_length() {
        // Deux passages de 5 s (0-5 et 10-15) pour 9 s au plus : le second recule à « fin. ».
        let words: Vec<Word> = [
            ("Un.", 0.0),
            ("Deux.", 4.0),
            ("Trois", 10.0),
            ("fin.", 12.7),
            ("Quatre", 13.5),
            ("cinq.", 14.0),
        ]
        .iter()
        .map(|(t, s)| w(t, *s))
        .collect();
        let mut bounds = vec![(0.0, 5.0), (10.0, 15.0)];
        fit_to(&words, &mut bounds, 9.0).unwrap();
        assert!((bounds[1].1 - 13.22).abs() < 1e-9, "{bounds:?}");
        // Impossible sous 2 s : Bob est prévenu.
        let mut tight = vec![(0.0, 5.0), (10.0, 15.0)];
        assert!(
            fit_to(&words, &mut tight, 2.0)
                .unwrap_err()
                .contains("max_s")
        );
    }

    #[test]
    fn a_passage_taken_from_a_failed_take_becomes_the_kept_take() {
        // La phrase dite deux fois, un raté entre les deux : un passage pris dans la première
        // prise devient la seconde.
        let text = "Ton contrat d'assurance tu l'as lu en entier ? Blah ! \
            Ton contrat d'assurance tu l'as lu en entier ? Bien.";
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, t)| w(t, i as f64 * 0.5))
            .collect();
        let second = words.iter().rposition(|w| w.text == "Ton").unwrap();
        let first_take = (0.0, words[7].end);
        let kept = without_failed_takes(&words, &[first_take]);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(kept[0].0 >= words[second].start - 0.2, "{kept:?}");
    }

    #[test]
    fn passages_that_all_vanish_give_an_error_not_a_crash() {
        let p = editor_core::model::Project::new(
            editor_core::ids::ProjectId("p".into()),
            editor_core::ids::SequenceId("s".into()),
        );
        let seq = p.active().unwrap().clone();
        // Deux passages exacts identiques et minuscules : rien ne reste.
        let input = json!({"label": "x", "passages": [
            {"media": "m", "from": 0, "to": 1, "exact": true},
            {"media": "m", "from": 0, "to": 1, "exact": true}]});
        let e = build(&seq, &input, "ai-1", &|_| Some(vec![])).unwrap_err();
        assert!(e.contains("no passage left"), "{e}");
    }

    #[test]
    fn a_word_said_twice_in_a_row_keeps_only_the_second() {
        let words: Vec<Word> = [
            ("Alors.", 0.0),
            ("C'est", 1.0),
            ("C'est", 1.5),
            ("simple.", 2.0),
        ]
        .iter()
        .map(|(t, s)| w(t, *s))
        .collect();
        let parts = without_stutters(&words, &[(0.0, 2.5)]);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert_eq!(parts[0], (0.0, 1.0));
        assert!((parts[1].0 - 1.47).abs() < 1e-9);
    }
    #[test]
    fn a_long_blank_inside_a_passage_is_removed_with_a_breath_kept() {
        // « Bon. » puis 2 s de blanc avant « Alors. » : deux morceaux, bords inchangés.
        let words: Vec<Word> = [("Bon.", 0.0), ("Alors.", 2.5)]
            .iter()
            .map(|(t, s)| w(t, *s))
            .collect();
        let parts = without_blanks(&words, &[(0.0, 3.0)]);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert_eq!(parts[0].0, 0.0);
        assert!(
            (parts[1].0 - 2.45).abs() < 1e-9 && parts[1].1 == 3.0,
            "{parts:?}"
        );
        // Un blanc court reste.
        let close: Vec<Word> = [("Bon", 0.0), ("alors.", 0.6)]
            .iter()
            .map(|(t, s)| w(t, *s))
            .collect();
        assert_eq!(without_blanks(&close, &[(0.0, 1.5)]).len(), 1);
    }

    #[test]
    fn a_passage_never_stops_mid_sentence_even_when_its_end_is_far() {
        // « Est-ce qu'il est sécurisé … vraiment ? » : la fin de phrase arrive 6 s après la fin
        // visée, au-delà des 4 s habituelles ; le passage va jusqu'à elle.
        let words: Vec<Word> = [
            ("Bon.", 0.0),
            ("Est-ce", 1.0),
            ("qu'il", 2.0),
            ("est", 3.0),
            ("sécurisé", 4.0),
            ("on", 6.0),
            ("verra", 8.0),
            ("vraiment", 9.5),
            ("?", 10.0),
        ]
        .iter()
        .map(|(t, s)| w(t, *s))
        .collect();
        let (_, to) = sentence_bounds(&words, 1.0, 4.2);
        assert!(to > 10.0, "{to}");
    }

    #[test]
    fn a_passage_ends_at_its_last_sentence_when_the_next_one_is_far() {
        let mut words = sample();
        // Une phrase sans fin avant 10 s : la fin recule à « cher. ».
        words.truncate(8);
        for (i, word) in words.iter_mut().enumerate().skip(5) {
            word.start = 4.0 + 3.0 * (i - 5) as f64;
            word.end = word.start + 0.4;
        }
        let (_, to) = sentence_bounds(&words, 1.0, 4.5);
        assert!((to - 3.02).abs() < 1e-9, "{to}");
    }
}
