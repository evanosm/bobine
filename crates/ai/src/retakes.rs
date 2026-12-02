//! Prises ratées (US-4.4) : repère dans le transcript les faux départs, quand on recommence une
//! phrase (`find_retakes`), et les prises RÉPÉTÉES des rushes bruts (`find_takes`, `find_all` pour
//! les deux), pour ne garder que la dernière prise. Fonctions PURES, à partir des mots horodatés.
//! Rien n'est coupé ici : les passages trouvés partent en proposition, l'utilisateur décide.
//!
//! Prudence voulue : une phrase n'est une prise ratée que si la suivante la REPREND (mêmes premiers
//! mots), peu après. Deux phrases qui commencent pareil mais disent chacune quelque chose de complet
//! (« Je pense que X. Je pense que Y. ») ne sont pas touchées quand la première va au bout.

use crate::silences::Span;
use crate::transcript::{Word, ends_sentence};
use serde::Serialize;

/// Pause qui sépare deux phrases (secondes).
const PAUSE: f64 = 0.3;
/// Au-delà, la phrase suivante n'est plus une reprise de la précédente (secondes).
const MAX_RESTART_GAP: f64 = 3.0;
/// Une reprise partielle doit répéter au moins ces premiers mots.
const MIN_SHARED_WORDS: usize = 3;

/// Un faux départ : le passage retiré (la prise abandonnée) et la prise gardée, en temps du MÉDIA.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retake {
    /// De l'abandon jusqu'au début de la reprise.
    pub removed: Span,
    pub kept: Span,
    pub removed_text: String,
    pub kept_text: String,
}

/// Une phrase : ses mots (indices dans le transcript) et ses mots utiles normalisés.
struct Phrase {
    first: usize,
    last: usize,
    tokens: Vec<String>,
    /// Laissée en suspens (« fin… », « Le pro- ») plutôt que finie par une pause ou un point.
    cut_off: bool,
}

/// Faux départs d'un transcript, dans l'ordre. `fillers` (hésitations : « euh », « ben ») sont
/// ignorés dans la comparaison : « euh aujourd'hui on… aujourd'hui on va » est une reprise.
pub fn find_retakes(words: &[Word], fillers: &[String]) -> Vec<Retake> {
    let fillers: Vec<String> = fillers.iter().map(|f| normalize(f)).collect();
    let phrases = phrases(words, &fillers);
    let mut found = Vec::new();
    for pair in phrases.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let gap = words[b.first].start - words[a.last].end;
        // Une question ou une exclamation reprise est un échange (« Un milliard ? » « Un milliard,
        // c'est tout petit. »), souvent par l'autre personne : jamais une prise ratée.
        if words[a.last].text.trim_end().ends_with(['?', '!']) {
            continue;
        }
        if gap > MAX_RESTART_GAP || !is_restart(a, b, ends_sentence(&words[a.last].text)) {
            continue;
        }
        found.push(Retake {
            removed: Span::new(words[a.first].start, words[b.first].start),
            kept: Span::new(words[b.first].start, words[b.last].end),
            removed_text: text(&words[a.first..=a.last]),
            kept_text: text(&words[b.first..=b.last]),
        });
    }
    found
}

/// `a` est-elle une prise abandonnée de `b` ?
fn is_restart(a: &Phrase, b: &Phrase, a_is_complete: bool) -> bool {
    if a.tokens.is_empty() || b.tokens.len() < 2 {
        return false;
    }
    let shared = shared_start(&a.tokens, &b.tokens);
    // Toute la phrase est reprise au début de la suivante : « On va… On va voir le produit ».
    // Un seul mot repris ne compte que s'il était coupé (« Le pro… Le produit ») ou laissé en
    // suspens (« fin… fin 2000 »), sinon « Bon. Bon, on commence » serait une prise ratée.
    if shared == a.tokens.len() && shared < b.tokens.len() {
        let cut_word = a.tokens.len() == 1 && (a.tokens[0] != b.tokens[0] || a.cut_off);
        return a.tokens.len() >= 2 || cut_word;
    }
    // Reprise partielle : on s'est arrêté en route puis on a recommencé. Seulement si la première
    // n'allait pas au bout (pas de point final) et qu'au moins la moitié en est reprise.
    !a_is_complete && shared >= MIN_SHARED_WORDS && shared * 2 >= a.tokens.len()
}

/// Nombre de premiers mots communs. Le dernier mot de `a` peut être coupé : « pro » pour « produit ».
fn shared_start(a: &[String], b: &[String]) -> usize {
    let mut n = 0;
    while n < a.len() && n < b.len() {
        let same = a[n] == b[n];
        let cut = n == a.len() - 1 && a[n].chars().count() >= 2 && b[n].starts_with(&a[n]);
        if !(same || cut) {
            break;
        }
        n += 1;
    }
    n
}

fn phrases(words: &[Word], fillers: &[String]) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = Vec::new();
    let mut current: Option<Phrase> = None;
    for (i, word) in words.iter().enumerate() {
        let token = normalize(&word.text);
        // `if let Some(p) = &mut current` : emprunte la phrase en cours pour la modifier.
        if let Some(p) = &mut current {
            p.last = i;
        } else {
            current = Some(Phrase {
                first: i,
                last: i,
                tokens: Vec::new(),
                cut_off: false,
            });
        }
        if let Some(p) = &mut current
            && !token.is_empty()
            && !fillers.contains(&token)
        {
            p.tokens.push(token);
        }
        let pause = words
            .get(i + 1)
            .is_some_and(|next| next.start - word.end > PAUSE);
        let cut_off = word.text.trim_end().ends_with(['-', '…']) || word.text.ends_with("...");
        if pause || cut_off || ends_sentence(&word.text) {
            if let Some(p) = &mut current {
                p.cut_off = cut_off;
            }
            out.extend(current.take());
        }
    }
    out.extend(current);
    // Une phrase faite seulement d'hésitations ne sépare pas deux prises.
    out.retain(|p| !p.tokens.is_empty());
    out
}

/// Une phrase n'est reprise qu'à moins de ce délai après son début (secondes) : au-delà, c'est
/// un rappel volontaire, pas une nouvelle prise.
const TAKE_WINDOW: f64 = 120.0;
/// Une phrase qui compte pour une prise : au moins ces mots utiles.
const TAKE_MIN_WORDS: usize = 4;
/// Part des mots communs (Jaccard) pour dire « la même phrase, redite ».
const SAME_SENTENCE: f64 = 0.6;
/// Part des phrases réelles d'un bloc retiré qui doivent être redites ensuite.
const BLOCK_REPEATED: f64 = 0.6;

/// Prises RÉPÉTÉES (rushes bruts, 2026-12-01) : la même phrase (ou le même passage) dite
/// plusieurs fois, avec des ratés entre deux (« Blah ! », « Non ! »). Chaque prise abandonnée,
/// et tout ce qui la sépare de la prise suivante, est retirée : seule la dernière prise reste.
/// Garde-fou : au moins `BLOCK_REPEATED` des phrases réelles du bloc doivent être redites après,
/// sinon le bloc contient du contenu dit une seule fois et n'est pas touché.
pub fn find_takes(words: &[Word], fillers: &[String]) -> Vec<Retake> {
    let fillers: Vec<String> = fillers.iter().map(|f| normalize(f)).collect();
    let phrases = phrases(words, &fillers);
    let start = |p: &Phrase| words[p.first].start;
    let real = |p: &Phrase| p.tokens.len() >= TAKE_MIN_WORDS;
    // La prochaine prise de la phrase `i` : la première phrase après elle, dans la fenêtre, qui
    // la redit.
    let next_take = |i: usize| -> Option<usize> {
        (i + 1..phrases.len())
            .take_while(|&j| start(&phrases[j]) - start(&phrases[i]) <= TAKE_WINDOW)
            .find(|&j| same_sentence(&phrases[i], &phrases[j]))
    };
    let mut found = Vec::new();
    let mut i = 0;
    while i < phrases.len() {
        let Some(j) = real(&phrases[i]).then(|| next_take(i)).flatten() else {
            i += 1;
            continue;
        };
        // Le bloc [i, j) : redit en grande partie après j ?
        let block: Vec<&Phrase> = phrases[i..j].iter().filter(|p| real(p)).collect();
        let window_end = start(&phrases[j]) + TAKE_WINDOW;
        let repeated = block
            .iter()
            .filter(|p| {
                phrases[j..]
                    .iter()
                    .take_while(|q| start(q) <= window_end)
                    .any(|q| same_sentence(p, q))
            })
            .count();
        if (repeated as f64) < BLOCK_REPEATED * block.len() as f64 {
            i += 1;
            continue;
        }
        let kept = &phrases[j];
        found.push(Retake {
            removed: Span::new(start(&phrases[i]), start(kept)),
            kept: Span::new(start(kept), words[kept.last].end),
            removed_text: text(&words[phrases[i].first..phrases[j].first]),
            kept_text: text(&words[kept.first..=kept.last]),
        });
        // La suite repart de la prise gardée : elle peut être abandonnée à son tour.
        i = j;
    }
    found
}

/// Deux phrases disent la même chose : assez de mots en commun (Jaccard). Les mêmes premiers mots
/// ne suffisent pas : « Je pense que X est bien. Je pense que Y est mieux. » sont deux phrases.
fn same_sentence(a: &Phrase, b: &Phrase) -> bool {
    if a.tokens.len() < TAKE_MIN_WORDS || b.tokens.len() < TAKE_MIN_WORDS {
        return false;
    }
    let set = |t: &[String]| t.iter().cloned().collect::<std::collections::BTreeSet<_>>();
    let (sa, sb) = (set(&a.tokens), set(&b.tokens));
    let common = sa.intersection(&sb).count() as f64;
    let all = sa.union(&sb).count() as f64;
    all > 0.0 && common / all >= SAME_SENTENCE
}

/// Faux départs ET prises répétées, sans chevauchement : un faux départ déjà dans un bloc de
/// prise retiré n'est pas compté deux fois.
pub fn find_all(words: &[Word], fillers: &[String]) -> Vec<Retake> {
    let takes = find_takes(words, fillers);
    let inside = |r: &Retake| {
        takes
            .iter()
            .any(|t| r.removed.start >= t.removed.start && r.removed.end <= t.removed.end)
    };
    let mut all: Vec<Retake> = find_retakes(words, fillers)
        .into_iter()
        .filter(|r| !inside(r))
        .chain(takes.iter().cloned())
        .collect();
    all.sort_by(|a, b| a.removed.start.total_cmp(&b.removed.start));
    all
}

/// Minuscules, sans ponctuation autour, apostrophe typographique ramenée à la droite.
fn normalize(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn text(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mots espacés de 0,1 s ; `|` marque une pause de 0,6 s.
    fn said(sentence: &str) -> Vec<Word> {
        let mut t = 0.0;
        let mut words = Vec::new();
        for token in sentence.split(' ') {
            if token == "|" {
                t += 0.6;
                continue;
            }
            words.push(Word {
                text: token.to_string(),
                start: t,
                end: t + 0.3,
                probability: 0.9,
            });
            t += 0.4;
        }
        words
    }

    fn fillers() -> Vec<String> {
        crate::silences::default_hesitations("fr")
    }

    #[test]
    fn a_passage_said_again_after_a_failed_take_keeps_only_the_last_take() {
        // Rush brut : la phrase, un raté, la même phrase réussie et la suite.
        let words = said(
            "Ton contrat d'assurance tu l'as lu en entier ? | Bah moi non plus. | Blah ! | \
             Ton contrat d'assurance tu l'as lu en entier ? | Eh ben moi non plus. | \
             Et c'est pour ça qu'on a créé WeSur.",
        );
        let takes = find_takes(&words, &fillers());
        assert_eq!(takes.len(), 1, "{takes:?}");
        // Retiré : de la première prise jusqu'au début de la seconde (le raté compris).
        assert!(takes[0].removed_text.starts_with("Ton contrat"));
        assert!(takes[0].removed_text.contains("Blah"));
        assert_eq!(takes[0].removed.start, words[0].start);
        let second = words.iter().rposition(|w| w.text == "Ton").unwrap();
        assert_eq!(takes[0].removed.end, words[second].start);
    }

    #[test]
    fn three_takes_keep_only_the_last_one() {
        let words = said(
            "On compare toutes les offres pour toi. | Non ! | \
             On compare toutes les offres pour toi, | zut. | \
             On compare toutes les offres pour toi. | Simple.",
        );
        let takes = find_takes(&words, &fillers());
        assert_eq!(takes.len(), 2, "{takes:?}");
        let last = words.iter().rposition(|w| w.text == "On").unwrap();
        assert_eq!(takes[1].removed.end, words[last].start);
    }

    #[test]
    fn two_different_sentences_that_start_alike_are_not_takes() {
        let words = said("Je pense que ce modèle est bien. | Je pense que cet autre est mieux.");
        assert!(find_takes(&words, &fillers()).is_empty());
    }

    #[test]
    fn content_said_once_between_two_takes_is_never_removed() {
        // La phrase est redite, mais entre les deux un vrai passage n'est dit qu'une fois.
        let words = said(
            "On compare toutes les offres pour toi. | Le prix dépend de ta voiture et de ton âge. | \
             Les garanties changent selon le contrat choisi. | \
             On compare toutes les offres pour toi.",
        );
        assert!(find_takes(&words, &fillers()).is_empty());
    }

    #[test]
    fn a_sentence_started_again_keeps_only_the_last_take() {
        let words = said("Aujourd'hui on va | Aujourd'hui on va parler du nouveau produit.");
        let found = find_retakes(&words, &fillers());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].removed_text, "Aujourd'hui on va");
        assert_eq!(
            found[0].kept_text,
            "Aujourd'hui on va parler du nouveau produit."
        );
        assert_eq!(found[0].removed.start, words[0].start);
        assert_eq!(found[0].removed.end, words[3].start);
    }

    #[test]
    fn a_take_abandoned_midway_is_removed_when_it_is_restarted() {
        let words =
            said("Le produit sort en mars avec | Le produit sort le 12 mars, avec deux couleurs.");
        let found = find_retakes(&words, &fillers());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].removed_text, "Le produit sort en mars avec");
    }

    #[test]
    fn a_word_cut_short_counts_as_a_false_start() {
        let found = find_retakes(&said("Le pro- Le produit est prêt."), &fillers());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].removed_text, "Le pro-");
    }

    #[test]
    fn a_word_left_hanging_then_said_again_is_a_false_start_but_a_full_word_is_not() {
        let found = find_retakes(&said("fin... fin 2000 les années."), &fillers());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].removed_text, "fin...");
        assert!(find_retakes(&said("Bon. Bon, on commence."), &fillers()).is_empty());
    }

    #[test]
    fn a_question_echoed_in_the_answer_is_not_a_false_start() {
        assert!(
            find_retakes(
                &said("Un milliard ? Un milliard, c'est tout petit."),
                &fillers()
            )
            .is_empty()
        );
    }

    #[test]
    fn hesitations_do_not_hide_a_restart() {
        let found = find_retakes(
            &said("Euh on va | euh | On va commencer par le début."),
            &fillers(),
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kept_text, "On va commencer par le début.");
    }

    #[test]
    fn several_false_starts_in_a_row_are_all_removed() {
        let found = find_retakes(
            &said("Bonjour à | Bonjour à tous | Bonjour à tous et bienvenue."),
            &fillers(),
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].kept_text, "Bonjour à tous et bienvenue.");
    }

    #[test]
    fn two_complete_sentences_that_start_alike_are_kept() {
        let words = said("Je pense que c'est utile. | Je pense que c'est rapide aussi.");
        assert!(find_retakes(&words, &fillers()).is_empty());
    }

    #[test]
    fn a_single_repeated_word_is_not_a_retake() {
        let words = said("Bon. | Bon, on commence tout de suite.");
        assert!(find_retakes(&words, &fillers()).is_empty());
    }

    #[test]
    fn a_restart_long_after_is_not_a_retake() {
        let mut words = said("On va voir | On va voir le résultat.");
        for w in words.iter_mut().skip(3) {
            w.start += 10.0;
            w.end += 10.0;
        }
        assert!(find_retakes(&words, &fillers()).is_empty());
    }

    #[test]
    fn unrelated_sentences_are_left_alone() {
        let words = said("On commence par la lumière. | Ensuite on règle le son.");
        assert!(find_retakes(&words, &fillers()).is_empty());
    }
}
