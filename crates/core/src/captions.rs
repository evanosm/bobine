//! Sous-titres (0.6.3) : une piste vidéo de rôle `Captions` dont chaque clip est un texte qui
//! garde sa source (`TextSource.caption`) : le média sous-titré et le temps de CHAQUE mot, relatif
//! au début du clip. Ainsi une coupe, un rognage ou un décalage du clip emporte les mots avec lui
//! (`shift`, `cut` dans `apply.rs`), et `normalize` (fin de chaque transaction) retire du texte les
//! mots qui sortent du clip ; un clip sans mot disparaît.
//!
//! Invariant (`problem`) : un mot du texte (séparé par des espaces ou des retours à la ligne) pour
//! une entrée de `words`. `SetTextContent` le maintient (même nombre : les temps restent ; sinon
//! les mots sont répartis à parts égales sur le clip).

use crate::graphics::TextSource;
use crate::ids::MediaId;
use crate::model::{Clip, ClipSource, Easing, Project, Track, TrackRole, Vec2};
use crate::text_animators::{
    AnimatorExtent, AnimatorFrame, AnimatorUnit, RangeUnits, SelectorOrder, SelectorShape, extent,
};
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Plus de mots qu'un sous-titre n'en porte jamais (projet reçu : borne dure).
pub const MAX_WORDS: usize = 400;

/// Un mot du sous-titre, en temps du CLIP (0 = début du clip). Un mot dont le milieu sort de
/// `[0, durée)` n'est plus dans le clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CaptionWord {
    pub start: Flicks,
    pub end: Flicks,
}

/// D'où vient un sous-titre : le média parlé, la plage de ce média qu'il couvre (indicative :
/// calculée en vitesse 1 après une coupe) et le temps de chaque mot dans le clip. Sans média
/// (`media: None`, import SRT/VTT) le sous-titre vaut par ses seuls temps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CaptionSource {
    #[serde(default)]
    pub media: Option<MediaId>,
    /// Début du premier mot dans le média.
    pub source_start: Flicks,
    /// Fin du dernier mot dans le média.
    pub source_end: Flicks,
    /// Un par mot du texte, dans l'ordre.
    pub words: Vec<CaptionWord>,
    /// Mot actif mis en valeur (0.6.3, styles animés). Posé par `SetCaptionStyle` ; hors du schéma
    /// de Bob (plafond de `request_size.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub highlight: Option<CaptionHighlight>,
}

/// Comment le mot actif d'un sous-titre (le dernier dont `start` est passé) ressort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum HighlightMode {
    /// Karaoké : tout le texte reste visible, le mot actif prend la couleur d'accent.
    Accent,
    /// Mot par mot : seul le mot actif est visible (à sa place dans le texte).
    Single,
    /// Mots à venir grisés : les mots pas encore dits prennent la couleur, ils passent à la
    /// couleur du texte au moment où ils sont dits (2026-11-30, style Konbini).
    Dim,
}

/// Mise en valeur du mot actif : couleur d'accent et agrandissement (1 = aucun, sans ressort).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CaptionHighlight {
    pub mode: HighlightMode,
    /// `#RRGGBB` ou `#RRGGBBAA`.
    pub color: String,
    /// De 1 à 2.
    pub scale: f32,
}

impl CaptionHighlight {
    pub fn problem(&self) -> Option<String> {
        if crate::graphics::parse_color(&self.color).is_none() {
            return Some("highlight color must be #RRGGBB or #RRGGBBAA".into());
        }
        if !(1.0..=2.0).contains(&self.scale) {
            return Some("highlight scale must be between 1 and 2".into());
        }
        None
    }
}

/// Indice du mot actif à l'instant `local` du clip : le dernier mot commencé (`start <= local`).
/// `None` avant le premier mot.
pub fn active_word(caption: &CaptionSource, local: Flicks) -> Option<usize> {
    caption.words.iter().rposition(|w| w.start <= local)
}

/// Animateurs de mot qui réalisent la mise en valeur à `local` : le MÊME mécanisme que les
/// animateurs de texte (aucun dessin à part), donc identique au lecteur et à l'export.
pub fn highlight_frames(caption: &CaptionSource, local: Flicks) -> Vec<AnimatorFrame> {
    let Some(highlight) = &caption.highlight else {
        return Vec::new();
    };
    let count = caption.words.len();
    let active = active_word(caption, local);
    let word = |start: usize, end: usize| AnimatorFrame {
        unit: AnimatorUnit::Word,
        range_units: RangeUnits::Index,
        start: start as f32,
        end: end as f32,
        offset: 0.0,
        shape: SelectorShape::Square,
        easing: Easing::Linear,
        order: SelectorOrder::Normal,
        seed: 0,
        amount: 1.0,
        position: Vec2::ZERO,
        opacity: 1.0,
        scale: 1.0,
        rotation: 0.0,
        blur: 0.0,
        tracking: 0.0,
        fill: None,
    };
    let accent = |i: usize| AnimatorFrame {
        fill: crate::graphics::parse_color(&highlight.color),
        scale: highlight.scale,
        ..word(i, i + 1)
    };
    match highlight.mode {
        HighlightMode::Accent => active.map(accent).into_iter().collect(),
        HighlightMode::Single => {
            // Avant le premier mot, le premier est montré.
            let i = active.unwrap_or(0);
            let hide = |start, end| AnimatorFrame {
                opacity: 0.0,
                ..word(start, end)
            };
            vec![hide(0, i), hide(i + 1, count), accent(i)]
        }
        HighlightMode::Dim => {
            // Les mots pas encore dits prennent la couleur ; le mot actif garde la sienne et
            // s'agrandit. Avant le premier mot, tout est à venir.
            let next = active.map_or(0, |i| i + 1);
            let dim = AnimatorFrame {
                fill: crate::graphics::parse_color(&highlight.color),
                ..word(next, count)
            };
            let grow = active.map(|i| AnimatorFrame {
                scale: highlight.scale,
                ..word(i, i + 1)
            });
            std::iter::once(dim).chain(grow).collect()
        }
    }
}

/// Marge des animateurs d'un texte : celle de ses animateurs, plus l'agrandissement du mot actif.
pub fn text_extent(text: &TextSource) -> AnimatorExtent {
    let mut out = extent(&text.animators);
    if let Some(h) = text.caption.as_ref().and_then(|c| c.highlight.as_ref()) {
        out.scale = out.scale.max(h.scale);
        out.turning_unit = out.turning_unit.max(AnimatorUnit::Word);
    }
    out
}

impl CaptionSource {
    /// Décale tous les mots (`delta` < 0 : le clip a perdu du début).
    pub(crate) fn shift(&mut self, delta: Flicks) {
        for word in self.words.iter_mut() {
            word.start = word.start + delta;
            word.end = word.end + delta;
        }
    }
}

/// Les mots d'un texte, chacun avec la séparation qui le précède (espace ou retour à la ligne).
pub fn tokens(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut sep_start = 0;
    let mut word_start: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(start) = word_start.take() {
                out.push((&text[sep_start..start], &text[start..i]));
                sep_start = i;
            }
        } else if word_start.is_none() {
            word_start = Some(i);
        }
    }
    if let Some(start) = word_start {
        out.push((&text[sep_start..start], &text[start..]));
    }
    out
}

/// Recolle des mots avec leurs séparations d'origine (celle du premier est jetée).
fn join(tokens: &[(&str, &str)]) -> String {
    let mut text = String::new();
    for (n, (sep, word)) in tokens.iter().enumerate() {
        if n > 0 {
            text.push_str(sep);
        }
        text.push_str(word);
    }
    text
}

/// `count` mots répartis à parts égales sur `duration`.
pub fn even_words(count: usize, duration: Flicks) -> Vec<CaptionWord> {
    let n = count.max(1) as i64;
    (0..count as i64)
        .map(|i| CaptionWord {
            start: Flicks(duration.0 * i / n),
            end: Flicks(duration.0 * (i + 1) / n),
        })
        .collect()
}

/// Nombre de caractères d'une ligne selon le format : 16 en vertical (lignes courtes des vidéos courtes, dans 70 % de la largeur), 28 en carré, 36 en large.
pub fn line_chars(width: u32, height: u32) -> usize {
    if u64::from(height) * 10 > u64::from(width) * 12 {
        16
    } else if u64::from(width) * 10 > u64::from(height) * 12 {
        36
    } else {
        28
    }
}

/// Nombre de lignes d'un sous-titre (maximum).
pub const MAX_LINES: usize = 2;

/// Les mots sur une ligne si elle tient dans `line_chars`, sinon sur deux lignes les plus
/// égales possible.
pub fn balance_lines(words: &[&str], line_chars: usize) -> String {
    let one = words.join(" ");
    if words.len() < 2 || one.chars().count() <= line_chars {
        return one;
    }
    let best = (1..words.len())
        .min_by_key(|&k| {
            let first = words[..k].join(" ").chars().count();
            let second = words[k..].join(" ").chars().count();
            first.max(second)
        })
        .unwrap_or(1);
    format!("{}\n{}", words[..best].join(" "), words[best..].join(" "))
}

/// Ce qui ne va pas dans le sous-titre d'un texte, pour `invariants::check`.
pub fn problem(text: &TextSource) -> Option<String> {
    let caption = text.caption.as_ref()?;
    if caption.words.len() > MAX_WORDS {
        return Some(format!("a caption has more than {MAX_WORDS} words"));
    }
    if caption.words.len() != tokens(&text.text).len() {
        return Some("caption words do not match the text".into());
    }
    if caption.words.iter().any(|w| w.end < w.start) {
        return Some("a caption word ends before it starts".into());
    }
    if caption.source_end < caption.source_start {
        return Some("caption source range is reversed".into());
    }
    caption
        .highlight
        .as_ref()
        .and_then(CaptionHighlight::problem)
}

/// Le milieu d'un mot est dans le clip ?
fn inside(word: &CaptionWord, duration: Flicks) -> bool {
    let middle = Flicks((word.start.0 + word.end.0).div_euclid(2));
    middle >= Flicks::ZERO && middle < duration
}

/// Après une transaction : retire le texte et les mots qui sortent de leur clip, et le clip qui
/// n'a plus aucun mot. Ne touche (copie à l'écriture) que ce qui change.
pub(crate) fn normalize(project: &mut Project) {
    for index in 0..project.sequences.len() {
        for t in 0..project.sequences[index].tracks.len() {
            let track = &project.sequences[index].tracks[t];
            if !track.clips.iter().any(needs_fit) {
                continue;
            }
            let clips: Vec<Clip> = track.clips.iter().filter_map(fitted).collect();
            let track: &mut Track = &mut project.sequences[index].tracks[t];
            let gone: Vec<_> = track
                .clips
                .iter()
                .filter(|c| !clips.iter().any(|k| k.id == c.id))
                .map(|c| c.id.clone())
                .collect();
            track.clips = clips.into_iter().collect();
            track
                .transitions
                .retain(|tr| !gone.contains(&tr.from) && !gone.contains(&tr.to));
        }
    }
}

fn needs_fit(clip: &Clip) -> bool {
    match &clip.source {
        ClipSource::Text(text) => text
            .caption
            .as_ref()
            .is_some_and(|c| c.words.iter().any(|w| !inside(w, clip.duration))),
        _ => false,
    }
}

/// Le clip réduit à ses mots présents, `None` s'il n'en reste aucun.
fn fitted(clip: &Clip) -> Option<Clip> {
    let ClipSource::Text(text) = &clip.source else {
        return Some(clip.clone());
    };
    let Some(caption) = &text.caption else {
        return Some(clip.clone());
    };
    if !needs_fit(clip) {
        return Some(clip.clone());
    }
    let all = tokens(&text.text);
    let kept: Vec<usize> = (0..caption.words.len())
        .filter(|&i| inside(&caption.words[i], clip.duration))
        .collect();
    let (&first, &last) = (kept.first()?, kept.last()?);
    let mut fixed = clip.clone();
    if let ClipSource::Text(new) = &mut fixed.source {
        let pieces: Vec<(&str, &str)> = kept.iter().filter_map(|&i| all.get(i).copied()).collect();
        new.text = join(&pieces);
        let words = &caption.words;
        let mut source = caption.clone();
        // Plage du média : mêmes écarts entre mots qu'avant (vitesse 1).
        source.source_start = caption.source_start + (words[first].start - words[0].start);
        source.source_end = source.source_start + (words[last].end - words[first].start);
        source.words = kept.iter().map(|&i| words[i]).collect();
        new.caption = Some(source);
    }
    Some(fixed)
}

/// Les clips de la piste de sous-titres (rôle `Captions`).
pub fn is_captions_track(track: &Track) -> bool {
    track.role == TrackRole::Captions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_keep_the_separator_before_each_word() {
        let t = tokens("un deux\ntrois");
        assert_eq!(t, vec![("", "un"), (" ", "deux"), ("\n", "trois")]);
        assert_eq!(join(&t[1..]), "deux\ntrois");
    }

    #[test]
    fn balance_lines_makes_two_even_lines_only_when_one_is_too_long() {
        let words = ["Bonjour", "à", "tous", "et", "bienvenue", "ici"];
        assert_eq!(balance_lines(&words, 40), "Bonjour à tous et bienvenue ici");
        assert_eq!(
            balance_lines(&words, 20),
            "Bonjour à tous\net bienvenue ici"
        );
    }

    #[test]
    fn line_chars_follow_the_format() {
        assert_eq!(line_chars(1080, 1920), 16);
        assert_eq!(line_chars(1920, 1080), 36);
        assert_eq!(line_chars(1080, 1080), 28);
    }
}
