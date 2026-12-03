//! Les VARIANTES d'un même moment : prises d'une même phrase (dans un rush ou d'un rush à
//! l'autre), même phrase au même moment vue par plusieurs caméras (deux transcripts du même
//! podcast), faux départ et sa reprise, plans voisins décrits pareil par le modèle vidéo.
//! Chaque groupe sera trié comme UN moment ; ses autres variantes restent consultables.

use super::moments::{MediaFacts, Moment, normalize};
use std::collections::BTreeSet;

/// Une phrase qui compte : au moins ces mots utiles.
const MIN_WORDS: usize = 4;
/// Part des mots communs (Jaccard) pour dire « la même phrase, redite » (comme `takes`).
const SAME: f64 = 0.6;
/// Ou : cette part des mots de la plus courte, dans l'ordre, sur au moins `MIN_ORDERED` mots
/// (une reprise avec un mot ajouté ou mal transcrit).
const SAME_ORDERED: f64 = 0.7;
const MIN_ORDERED: usize = 6;
/// Deux prises d'une même phrase durent à peu près pareil.
const MIN_LENGTH_RATIO: f64 = 0.5;
/// Dans un même média, une prise redite l'est dans les minutes qui suivent : au-delà, deux
/// phrases semblables sont deux moments (refrain, formule qui revient dans un podcast).
const SAME_MEDIA_WITHIN_S: f64 = 300.0;
/// Deux plans voisins sont redondants si le modèle vidéo les décrit avec ces mots communs.
const SAME_SHOT: f64 = 0.5;
const MIN_SHOT_WORDS: usize = 3;

/// Groupes de variantes : indices dans `moments`, chaque groupe dans l'ordre du temps, les groupes
/// dans l'ordre de leur premier moment (média, puis temps). Un moment sans variante est seul.
pub fn group(moments: &[Moment], facts: &[MediaFacts]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..moments.len()).collect();
    // Union-find : chaque moment pointe vers un représentant de son groupe.
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    fn join(parent: &mut [usize], a: usize, b: usize) {
        let (ra, rb) = (root(parent, a), root(parent, b));
        if ra != rb {
            parent[ra.max(rb)] = ra.min(rb);
        }
    }
    let speech: Vec<usize> = (0..moments.len())
        .filter(|&i| moments[i].kind == "speech")
        .collect();
    for (k, &a) in speech.iter().enumerate() {
        for &b in &speech[k + 1..] {
            if same_line(&moments[a], &moments[b]) {
                join(&mut parent, a, b);
            }
        }
    }
    // Faux départ (un seul moment abandonné) et la prise qui le reprend.
    for f in facts {
        for retake in &f.retakes {
            let inside: Vec<usize> = (0..moments.len())
                .filter(|&i| {
                    let m = &moments[i];
                    m.media == f.id
                        && m.kind == "speech"
                        && m.start < retake.removed.end
                        && m.end > retake.removed.start
                })
                .collect();
            let kept = (0..moments.len()).find(|&i| {
                let m = &moments[i];
                m.media == f.id
                    && m.kind == "speech"
                    && m.start <= retake.kept.start + 0.2
                    && m.end > retake.kept.start
            });
            if let ([only], Some(kept)) = (inside.as_slice(), kept)
                && *only != kept
            {
                join(&mut parent, *only, kept);
            }
        }
    }
    // Plans voisins du même média décrits pareil.
    for i in 1..moments.len() {
        let (a, b) = (&moments[i - 1], &moments[i]);
        if a.media == b.media
            && a.kind == "shot"
            && b.kind == "shot"
            && let (Some(x), Some(y)) = (&a.described, &b.described)
            && same_description(x, y)
        {
            join(&mut parent, i - 1, i);
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slot: Vec<Option<usize>> = vec![None; moments.len()];
    for i in 0..moments.len() {
        let r = root(&mut parent, i);
        match slot[r] {
            Some(g) => groups[g].push(i),
            None => {
                slot[r] = Some(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    groups
}

/// Deux phrases sont deux prises de la même chose.
fn same_line(a: &Moment, b: &Moment) -> bool {
    let (ta, tb) = (&a.tokens, &b.tokens);
    if ta.len() < MIN_WORDS || tb.len() < MIN_WORDS {
        return false;
    }
    if a.media == b.media && (a.start - b.start).abs() > SAME_MEDIA_WITHIN_S {
        return false;
    }
    let (la, lb) = (a.end - a.start, b.end - b.start);
    if la.min(lb) < la.max(lb) * MIN_LENGTH_RATIO {
        return false;
    }
    let (sa, sb): (BTreeSet<&String>, BTreeSet<&String>) =
        (ta.iter().collect(), tb.iter().collect());
    let jaccard = sa.intersection(&sb).count() as f64 / sa.union(&sb).count().max(1) as f64;
    if jaccard >= SAME {
        return true;
    }
    let shorter = ta.len().min(tb.len());
    shorter >= MIN_ORDERED && common_in_order(ta, tb) as f64 >= SAME_ORDERED * shorter as f64
}

/// Longueur de la plus longue sous-suite commune (mots dans le même ordre).
fn common_in_order(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y {
                diagonal + 1
            } else {
                row[j + 1].max(row[j])
            };
            diagonal = up;
        }
    }
    row[b.len()]
}

fn same_description(a: &str, b: &str) -> bool {
    let words = |s: &str| -> BTreeSet<String> {
        s.split_whitespace()
            .map(normalize)
            .filter(|w| w.chars().count() > 2)
            .collect()
    };
    let (sa, sb) = (words(a), words(b));
    if sa.len() < MIN_SHOT_WORDS || sb.len() < MIN_SHOT_WORDS {
        return false;
    }
    sa.intersection(&sb).count() as f64 / sa.union(&sb).count() as f64 >= SAME_SHOT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> Vec<String> {
        text.split_whitespace().map(normalize).collect()
    }

    #[test]
    fn a_take_with_one_word_added_is_still_the_same_line() {
        let a = tokens("une assurance qui tombe pile au bon moment pour toi");
        let b = tokens("une assurance qui nous tombe pile au bon moment pour toi");
        assert!(common_in_order(&a, &b) >= 10);
    }

    fn line(media: &str, start: f64, text: &str) -> Moment {
        Moment {
            id: String::new(),
            media: media.into(),
            start,
            end: start + 3.0,
            kind: "speech".into(),
            text: text.into(),
            tags: Vec::new(),
            score: super::super::moments::Score::default(),
            tokens: tokens(text),
            described: None,
            abandoned: false,
            strong: false,
        }
    }

    #[test]
    fn the_same_line_on_two_cameras_is_one_moment_but_a_line_said_again_much_later_is_another() {
        let text = "on compare trente assureurs pour vous";
        // Deux fichiers sans horloge commune : seul le texte dit que c'est le même instant.
        let moments = [line("cam-a", 600.0, text), line("cam-b", 12.0, text)];
        assert_eq!(group(&moments, &[]), vec![vec![0, 1]]);
        let alone = group(
            &[line("cam-a", 600.0, text), line("cam-a", 1900.0, text)],
            &[],
        );
        assert_eq!(
            alone.len(),
            2,
            "même rush, vingt minutes plus tard : un autre moment"
        );
    }

    #[test]
    fn two_neighbor_shots_described_alike_are_redundant() {
        assert!(same_description(
            "bride walks down the aisle with her father",
            "the bride walks down the aisle, father beside her"
        ));
        assert!(!same_description(
            "bride walks down the aisle",
            "guests throw rice outside the church"
        ));
    }
}
