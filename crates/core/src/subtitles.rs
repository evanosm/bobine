//! Import et export de sous-titres SRT et WebVTT (0.6.3). Fonctions PURES : du texte vers des
//! `Cue` (et inversement), puis des `Cue` vers la commande `AddCaptions`. Aucun fichier ici : la
//! lecture passe par `persist::read_limited` (taille plafonnée) côté application.
//!
//! Un fichier reçu est HOSTILE : taille, nombre d'entrées et longueur du texte sont plafonnés, une
//! entrée mal formée est ignorée (et comptée dans `Parsed::skipped`), jamais une panique. Les temps
//! sont des `Flicks` entiers, jamais des flottants.

use crate::captions::{self, CaptionSource, MAX_WORDS};
use crate::command::{AddCaptions, CaptionItem};
use crate::graphics::TextStylePatch;
use crate::ids::TrackId;
use crate::model::{ClipSource, Track, Vec2};
use crate::time::FLICKS_PER_SECOND;
use crate::{Flicks, Rational};

/// Taille maximale d'un fichier de sous-titres lu (4 Mo : un film de trois heures en pèse moins de 1).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Nombre maximal d'entrées gardées (celui d'`AddCaptions`).
pub const MAX_CUES: usize = 5000;
/// Nombre maximal de caractères du texte d'une entrée (le reste est coupé).
pub const MAX_CUE_CHARS: usize = 2000;
/// Fin maximale d'une entrée : 100 heures.
const MAX_SECONDS: i64 = 100 * 3600;
/// Flicks par milliseconde (exact : 705 600 000 / 1 000).
const FLICKS_PER_MS: i64 = FLICKS_PER_SECOND / 1000;

/// Une entrée : du `start` à `end` (début inclus, fin exclue), texte sur une ou plusieurs lignes (`\n`).
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: Flicks,
    pub end: Flicks,
    pub text: String,
}

/// Le résultat d'une lecture : les entrées gardées et le nombre d'entrées ignorées.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    pub cues: Vec<Cue>,
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Srt,
    Vtt,
}

impl Format {
    /// Extension du fichier, sans point.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Srt => "srt",
            Format::Vtt => "vtt",
        }
    }
}

// --- Lecture ---------------------------------------------------------------------------------

/// Décode les octets d'un fichier : UTF-8 (sans BOM, caractères invalides remplacés) ou UTF-16 avec BOM.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |little: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if little {
                    u16::from_le_bytes(*p)
                } else {
                    u16::from_be_bytes(*p)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return utf16(true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return utf16(false);
    }
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// Lit un fichier SRT ou WebVTT : le format est reconnu à l'en-tête `WEBVTT`.
pub fn parse(text: &str) -> Parsed {
    if text.trim_start_matches('\u{feff}').starts_with("WEBVTT") {
        parse_vtt(text)
    } else {
        parse_srt(text)
    }
}

/// SRT : `index`, `hh:mm:ss,mmm --> hh:mm:ss,mmm`, texte sur plusieurs lignes, ligne vide.
pub fn parse_srt(text: &str) -> Parsed {
    parse_blocks(text, Format::Srt)
}

/// WebVTT : en-tête, entrées avec identifiant facultatif, heures facultatives, réglages de
/// position ignorés ; NOTE, STYLE et REGION ignorés sans être comptés comme erreurs.
pub fn parse_vtt(text: &str) -> Parsed {
    parse_blocks(text, Format::Vtt)
}

fn parse_blocks(text: &str, format: Format) -> Parsed {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut parsed = Parsed::default();
    let mut block: Vec<&str> = Vec::new();
    // Une ligne vide (ou faite d'espaces) termine le bloc ; `None` ferme le dernier.
    for line in text.split('\n').map(Some).chain(std::iter::once(None)) {
        match line {
            Some(l) if !l.trim().is_empty() => block.push(l),
            _ => {
                if !block.is_empty() {
                    read_block(&block, format, &mut parsed);
                    block.clear();
                }
            }
        }
    }
    parsed
}

fn read_block(lines: &[&str], format: Format, parsed: &mut Parsed) {
    let first = lines[0].trim_start();
    if format == Format::Vtt
        && (first.starts_with("WEBVTT")
            || ["NOTE", "STYLE", "REGION"].iter().any(|k| {
                first == *k
                    || first.starts_with(&format!("{k} "))
                    || first.starts_with(&format!("{k}\t"))
            }))
    {
        return;
    }
    // L'index SRT ou l'identifiant VTT précède la ligne de temps : on la cherche dans les deux premières lignes.
    let Some(at) = lines.iter().take(2).position(|l| l.contains("-->")) else {
        parsed.skipped += 1;
        return;
    };
    let Some((start, end)) = parse_timing(lines[at]) else {
        parsed.skipped += 1;
        return;
    };
    let text = clean_text(&lines[at + 1..]);
    if end <= start || text.is_empty() || parsed.cues.len() >= MAX_CUES {
        parsed.skipped += 1;
        return;
    }
    parsed.cues.push(Cue { start, end, text });
}

/// `début --> fin [réglages]`.
fn parse_timing(line: &str) -> Option<(Flicks, Flicks)> {
    let (left, right) = line.split_once("-->")?;
    let start = parse_time(left.trim())?;
    // Après la fin, les réglages VTT (`align:start line:0`) sont séparés par une espace.
    let end = parse_time(right.split_whitespace().next()?)?;
    Some((start, end))
}

/// `hh:mm:ss,mmm`, `hh:mm:ss.mmm` ou `mm:ss.mmm` (heures facultatives en VTT).
fn parse_time(text: &str) -> Option<Flicks> {
    let parts: Vec<&str> = text.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [m, s] => ("0", *m, *s),
        [h, m, s] => (*h, *m, *s),
        _ => return None,
    };
    let (seconds, fraction) = match s.split_once([',', '.']) {
        Some((s, f)) => (s, f),
        None => (s, ""),
    };
    let number = |t: &str, max_digits: usize| -> Option<i64> {
        let ok = !t.is_empty() && t.len() <= max_digits && t.bytes().all(|b| b.is_ascii_digit());
        if ok { t.parse().ok() } else { None }
    };
    let (h, m, seconds) = (number(h, 4)?, number(m, 2)?, number(seconds, 2)?);
    if m > 59 || seconds > 59 {
        return None;
    }
    let total = h * 3600 + m * 60 + seconds;
    if total > MAX_SECONDS {
        return None;
    }
    // Fraction : au plus 9 chiffres utiles, lue comme une fraction décimale exacte.
    let mut digits = fraction.to_owned();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.truncate(9);
    let frac = if digits.is_empty() {
        0
    } else {
        let value: i128 = digits.parse().ok()?;
        (value * i128::from(FLICKS_PER_SECOND) / 10i128.pow(digits.len() as u32)) as i64
    };
    Some(Flicks(total * FLICKS_PER_SECOND + frac))
}

/// Texte d'une entrée : balises (`<i>`, `<c.rouge>`, `<00:01.000>`, `{\an8}`) retirées, entités
/// décodées, lignes rognées, lignes vides jetées, longueur plafonnée.
fn clean_text(lines: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        let stripped = strip_tags(line);
        let decoded = decode_entities(&stripped);
        let trimmed = decoded.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
    }
    let joined = out.join("\n");
    if joined.chars().count() > MAX_CUE_CHARS {
        joined
            .chars()
            .take(MAX_CUE_CHARS)
            .collect::<String>()
            .trim_end()
            .to_owned()
    } else {
        joined
    }
}

fn strip_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut closing: Option<char> = None;
    for ch in line.chars() {
        match closing {
            Some(end) if ch == end => closing = None,
            Some(_) => {}
            None if ch == '<' => closing = Some('>'),
            None if ch == '{' => closing = Some('}'),
            None => out.push(ch),
        }
    }
    // Une balise jamais fermée (`1 < 2`) garde son texte : on le rend tel quel.
    if closing.is_some() {
        let open = line.rfind(['<', '{']).unwrap_or(0);
        out.push_str(&line[open..]);
    }
    out
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    text.replace("&nbsp;", " ")
        .replace("&lrm;", "")
        .replace("&rlm;", "")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

// --- Écriture --------------------------------------------------------------------------------

/// Le fichier SRT : numérotées à partir de 1, temps `hh:mm:ss,mmm`.
pub fn write_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (n, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            n + 1,
            timestamp(cue.start, ','),
            timestamp(cue.end, ','),
            body(&cue.text)
        ));
    }
    out
}

/// Le fichier WebVTT (en-tête, temps `hh:mm:ss.mmm`, `&` et `<` échappés).
pub fn write_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        let text = body(&cue.text).replace('&', "&amp;").replace('<', "&lt;");
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            timestamp(cue.start, '.'),
            timestamp(cue.end, '.'),
            text
        ));
    }
    out
}

pub fn write(cues: &[Cue], format: Format) -> String {
    match format {
        Format::Srt => write_srt(cues),
        Format::Vtt => write_vtt(cues),
    }
}

/// Texte d'une entrée : pas de ligne vide (elle terminerait l'entrée), pas de `-->`.
fn body(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .replace("-->", "->")
}

/// `hh:mm:ss<sep>mmm`, arrondi à la milliseconde la plus proche.
fn timestamp(time: Flicks, separator: char) -> String {
    let ms = (time.0.max(0) + FLICKS_PER_MS / 2) / FLICKS_PER_MS;
    format!(
        "{:02}:{:02}:{:02}{separator}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

// --- Piste de sous-titres <-> entrées ---------------------------------------------------------

/// Les entrées d'une piste de sous-titres : un clip texte = une entrée, par ordre chronologique.
pub fn cues_of_track(track: &Track) -> Vec<Cue> {
    let mut cues: Vec<Cue> = track
        .clips
        .iter()
        .filter_map(|clip| match &clip.source {
            ClipSource::Text(text) if !text.text.trim().is_empty() => Some(Cue {
                start: clip.timeline_start,
                end: clip.end(),
                text: text.text.clone(),
            }),
            _ => None,
        })
        .collect();
    cues.sort_by_key(|c| (c.start, c.end));
    cues
}

/// Garde la partie des entrées comprise dans `[from, to)` et la ramène à zéro (export d'une plage).
pub fn crop_cues(cues: Vec<Cue>, from: Flicks, to: Flicks) -> Vec<Cue> {
    cues.into_iter()
        .filter_map(|c| {
            let (start, end) = (c.start.max(from), c.end.min(to));
            (end > start).then(|| Cue {
                start: start - from,
                end: end - from,
                text: c.text,
            })
        })
        .collect()
}

/// La commande qui pose les entrées lues en piste de sous-titres (UNE commande, donc une
/// transaction). Les temps sont calés sur l'image ; un chevauchement est recoupé au début de
/// l'entrée suivante (le mode libre refuse les recouvrements) ; une entrée qui n'a plus de durée
/// est ignorée et comptée. `None` : plus aucune entrée.
pub fn import_command(
    cues: &[Cue],
    fps: Rational,
    track: &TrackId,
    name: &str,
    id_prefix: &str,
    look: Option<(TextStylePatch, Vec2)>,
) -> Option<(AddCaptions, u32)> {
    let mut sorted: Vec<&Cue> = cues.iter().collect();
    sorted.sort_by_key(|c| (c.start, c.end));
    let mut items = Vec::new();
    let mut dropped = 0u32;
    // Première image libre : pas de recouvrement avec l'entrée précédente.
    let mut free = 0i64;
    for cue in sorted.into_iter().take(MAX_CUES) {
        let start = cue.start.to_frame_nearest(fps).max(free);
        let end = cue.end.to_frame_nearest(fps).max(start + 1);
        let words: Vec<&str> = cue.text.split_whitespace().take(MAX_WORDS).collect();
        if words.is_empty() {
            dropped += 1;
            continue;
        }
        // Deux lignes au plus : le texte d'origine s'il tient, sinon réparti à parts égales.
        let lines = cue.text.lines().filter(|l| !l.trim().is_empty()).count();
        let text =
            if lines <= captions::MAX_LINES && cue.text.split_whitespace().count() <= MAX_WORDS {
                cue.text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                captions::balance_lines(&words, 36)
            };
        let at = Flicks::from_frame(start, fps);
        let duration = Flicks::from_frame(end, fps) - at;
        items.push(CaptionItem {
            caption: CaptionSource {
                media: None,
                source_start: Flicks::ZERO,
                source_end: duration,
                words: captions::even_words(words.len(), duration),
                highlight: None,
            },
            text,
            at,
            duration,
        });
        free = end;
    }
    if items.is_empty() {
        return None;
    }
    let (style, position) = match look {
        Some((style, position)) => (Some(style), Some(position)),
        None => (None, None),
    };
    Some((
        AddCaptions {
            track: track.clone(),
            name: Some(name.into()),
            id_prefix: id_prefix.into(),
            items,
            style,
            position,
        },
        dropped,
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;

    fn ms(n: i64) -> Flicks {
        Flicks(n * FLICKS_PER_MS)
    }

    fn fps() -> Rational {
        Rational::new(25, 1).unwrap()
    }

    fn track() -> TrackId {
        TrackId("t".into())
    }

    #[test]
    fn un_srt_simple_donne_ses_entrees_avec_les_temps_exacts() {
        let p = parse_srt(
            "1\n00:00:01,500 --> 00:00:03,250\nBonjour\nle monde\n\n2\n01:02:03,004 --> 01:02:04,000\nSuite\n",
        );
        assert_eq!(p.skipped, 0);
        assert_eq!(p.cues.len(), 2);
        assert_eq!(p.cues[0].start, ms(1500));
        assert_eq!(p.cues[0].end, ms(3250));
        assert_eq!(p.cues[0].text, "Bonjour\nle monde");
        assert_eq!(p.cues[1].start, ms(3_723_004));
    }

    #[test]
    fn un_srt_en_crlf_avec_bom_se_lit_comme_un_autre() {
        let bytes = b"\xEF\xBB\xBF1\r\n00:00:00,000 --> 00:00:01,000\r\nA\r\n\r\n2\r\n00:00:01,000 --> 00:00:02,000\r\nB\r\n";
        let p = parse(&decode(bytes));
        assert_eq!(p.cues.len(), 2);
        assert_eq!(p.cues[1].text, "B");
    }

    #[test]
    fn un_vtt_sans_heures_avec_reglages_notes_et_balises_se_lit() {
        let vtt = "WEBVTT - titre\n\nNOTE un commentaire\nsur deux lignes\n\nSTYLE\n::cue { color: red }\n\n\
            intro\n00:01.000 --> 00:02.500 align:start line:0%\n<v Marie><b>Salut</b> <c.rouge>toi</c> &amp; <00:01.500>vous\n\n\
            01:00:00.000 --> 01:00:01.000\nHeure\n";
        let p = parse(vtt);
        assert_eq!(p.skipped, 0);
        assert_eq!(p.cues.len(), 2);
        assert_eq!(p.cues[0].start, ms(1000));
        assert_eq!(p.cues[0].end, ms(2500));
        assert_eq!(p.cues[0].text, "Salut toi & vous");
        assert_eq!(p.cues[1].start, ms(3_600_000));
    }

    #[test]
    fn les_balises_srt_et_les_codes_ass_sont_retires() {
        let p = parse_srt("1\n00:00:00,000 --> 00:00:01,000\n{\\an8}<i>Haut</i>\n");
        assert_eq!(p.cues[0].text, "Haut");
    }

    #[test]
    fn un_inferieur_isole_garde_son_texte() {
        let p = parse_srt("1\n00:00:00,000 --> 00:00:01,000\n1 < 2\n");
        assert_eq!(p.cues[0].text, "1 < 2");
    }

    #[test]
    fn une_entree_dont_la_fin_precede_le_debut_est_ignoree_et_comptee() {
        let p = parse_srt(
            "1\n00:00:05,000 --> 00:00:04,000\nA\n\n2\n00:00:05,000 --> 00:00:05,000\nB\n\n3\n00:00:06,000 --> 00:00:07,000\nC\n",
        );
        assert_eq!(p.cues.len(), 1);
        assert_eq!(p.skipped, 2);
    }

    #[test]
    fn les_entrees_vides_ou_mal_formees_sont_ignorees_et_comptees() {
        let p = parse_srt(
            "1\n00:00:01,000 --> 00:00:02,000\n\n\n2\nn'importe quoi\n\n3\n00:61:00,000 --> 00:62:00,000\nX\n\n4\n00:00:01,0x0 --> 00:00:02,000\nY\n\n5\n00:00:03,000 --> 00:00:04,000\nBon\n",
        );
        assert_eq!(p.cues.len(), 1);
        assert_eq!(p.cues[0].text, "Bon");
        assert_eq!(p.skipped, 4);
    }

    #[test]
    fn les_chevauchements_sont_toleres_a_la_lecture() {
        let p = parse_srt(
            "1\n00:00:01,000 --> 00:00:05,000\nA\n\n2\n00:00:02,000 --> 00:00:03,000\nB\n",
        );
        assert_eq!(p.cues.len(), 2);
    }

    #[test]
    fn le_nombre_d_entrees_est_plafonne() {
        let mut text = String::new();
        for n in 0..(MAX_CUES + 50) {
            text.push_str(&format!("{n}\n00:00:00,000 --> 00:00:01,000\nx\n\n"));
        }
        let p = parse_srt(&text);
        assert_eq!(p.cues.len(), MAX_CUES);
        assert_eq!(p.skipped, 50);
    }

    #[test]
    fn un_texte_demesure_est_coupe_et_un_temps_demesure_refuse() {
        let long = "a".repeat(MAX_CUE_CHARS * 3);
        let p = parse_srt(&format!(
            "1\n00:00:00,000 --> 00:00:01,000\n{long}\n\n2\n9999:00:00,000 --> 9999:00:01,000\nB\n"
        ));
        assert_eq!(p.cues.len(), 1);
        assert_eq!(p.cues[0].text.chars().count(), MAX_CUE_CHARS);
        assert_eq!(p.skipped, 1);
    }

    #[test]
    fn la_fraction_de_seconde_est_exacte_sans_flottant() {
        assert_eq!(parse_time("00:00:00,001"), Some(ms(1)));
        assert_eq!(parse_time("00:00:00.5"), Some(ms(500)));
        assert_eq!(parse_time("00:00:01"), Some(Flicks::from_seconds(1)));
        assert_eq!(parse_time("-1:00:00,000"), None);
    }

    #[test]
    fn utf16_avec_bom_est_decode() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "1\n00:00:00,000 --> 00:00:01,000\nÉté\n".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(parse(&decode(&bytes)).cues[0].text, "Été");
    }

    #[test]
    fn ecrire_puis_relire_un_srt_rend_les_memes_entrees() {
        let cues = vec![
            Cue {
                start: ms(0),
                end: ms(1234),
                text: "Un\ndeux".into(),
            },
            Cue {
                start: ms(3_661_001),
                end: ms(3_662_000),
                text: "Trois".into(),
            },
        ];
        let text = write_srt(&cues);
        assert!(text.starts_with("1\n00:00:00,000 --> 00:00:01,234\nUn\ndeux\n\n2\n01:01:01,001"));
        assert_eq!(parse_srt(&text).cues, cues);
    }

    #[test]
    fn ecrire_puis_relire_un_vtt_rend_les_memes_entrees_et_echappe() {
        let cues = vec![Cue {
            start: ms(500),
            end: ms(2500),
            text: "A & <B>".into(),
        }];
        let text = write_vtt(&cues);
        assert!(text.starts_with("WEBVTT\n\n00:00:00.500 --> 00:00:02.500\nA &amp; &lt;B>"));
        assert_eq!(parse_vtt(&text).cues, cues);
    }

    #[test]
    fn un_texte_avec_fleche_ou_ligne_vide_ne_casse_pas_le_fichier() {
        let cues = vec![Cue {
            start: ms(0),
            end: ms(1000),
            text: "a --> b\n\nc".into(),
        }];
        let back = parse_srt(&write_srt(&cues));
        assert_eq!(back.cues.len(), 1);
        assert_eq!(back.cues[0].text, "a -> b\nc");
    }

    #[test]
    fn l_import_pose_un_clip_par_entree_sans_media_avec_des_mots_egaux() {
        let cues = parse_srt("1\n00:00:01,000 --> 00:00:03,000\nun deux trois quatre\n").cues;
        let (cmd, dropped) =
            import_command(&cues, fps(), &track(), "Sous-titres", "imp", None).unwrap();
        assert_eq!(dropped, 0);
        let item = &cmd.items[0];
        assert_eq!(item.at, Flicks::from_seconds(1));
        assert_eq!(item.duration, Flicks::from_seconds(2));
        assert_eq!(item.caption.media, None);
        assert_eq!(item.caption.words.len(), 4);
        assert_eq!(item.caption.words[3].end, item.duration);
    }

    #[test]
    fn l_import_recoupe_les_chevauchements() {
        let cues = parse_srt(
            "1\n00:00:01,000 --> 00:00:05,000\nA\n\n2\n00:00:02,000 --> 00:00:06,000\nB\n",
        )
        .cues;
        let (cmd, _) = import_command(&cues, fps(), &track(), "S", "imp", None).unwrap();
        assert_eq!(cmd.items.len(), 2);
        assert_eq!(cmd.items[0].at + cmd.items[0].duration, cmd.items[1].at);
    }

    #[test]
    fn l_import_ramene_un_long_texte_a_deux_lignes_et_400_mots() {
        let many = vec!["mot"; 500].join(" ");
        let cues = vec![Cue {
            start: ms(0),
            end: ms(10_000),
            text: many,
        }];
        let (cmd, _) = import_command(&cues, fps(), &track(), "S", "imp", None).unwrap();
        assert_eq!(cmd.items[0].caption.words.len(), MAX_WORDS);
        assert!(cmd.items[0].text.lines().count() <= 2);
        let three = vec![Cue {
            start: ms(0),
            end: ms(1000),
            text: "a\nb\nc".into(),
        }];
        let (cmd, _) = import_command(&three, fps(), &track(), "S", "imp", None).unwrap();
        assert!(cmd.items[0].text.lines().count() <= 2);
    }

    #[test]
    fn recadrer_les_entrees_sur_une_plage_les_ramene_a_zero() {
        let cues = vec![
            Cue {
                start: ms(0),
                end: ms(1000),
                text: "avant".into(),
            },
            Cue {
                start: ms(1500),
                end: ms(4000),
                text: "dedans".into(),
            },
        ];
        let out = crop_cues(cues, ms(1000), ms(3000));
        assert_eq!(
            out,
            vec![Cue {
                start: ms(500),
                end: ms(2000),
                text: "dedans".into()
            }]
        );
    }

    /// Fuzz léger : un générateur congruentiel (déterministe) fabrique des entrées hostiles.
    #[test]
    fn une_entree_aleatoire_ne_fait_jamais_paniquer() {
        let pieces = [
            "1",
            "\n",
            "\r\n",
            "\n\n",
            "-->",
            " --> ",
            "00:00:01,000",
            "01:02.5",
            "WEBVTT",
            "NOTE",
            "<",
            ">",
            "{",
            "}",
            "&amp;",
            "é",
            "9999999999",
            ":",
            ",",
            ".",
            " ",
            "\u{feff}",
            "x",
        ];
        let mut seed = 12345u64;
        for _ in 0..3000 {
            let mut text = String::new();
            for _ in 0..40 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                text.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            let p = parse(&text);
            let _ = import_command(&p.cues, fps(), &track(), "S", "p", None);
            let _ = write_vtt(&p.cues);
        }
        for n in 0..500u32 {
            let bytes: Vec<u8> = (0..64)
                .map(|i| (n.wrapping_mul(2654435761).wrapping_add(i * 97) >> 3) as u8)
                .collect();
            let _ = parse(&decode(&bytes));
        }
    }
}
