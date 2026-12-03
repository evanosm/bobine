//! Ce que le modèle voit d'une sélection, en peu de tokens : les clips, leurs repères MESURÉS
//! (débuts de clip, phrases et mots dits, attaques du son, pics sonores, battements), les
//! personnes détectées (de gauche à droite), des zones du cadre, la bibliothèque de
//! l'utilisateur. Chaque candidat porte un numéro (`w12`, `p1`, `r5`, `L3`) : le modèle cite un
//! numéro, jamais un instant ni des coordonnées. Rust garde les valeurs mesurées.

use super::{EffectRequest, LibraryItem, say};
use crate::agent::AgentHost;
use crate::faces::{self, Faces};
use crate::signals;
use editor_core::Flicks;
use editor_core::ids::ClipId;
use editor_core::model::{Clip, ClipSource, Project, Sequence, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;

/// Mots listés au plus (au-delà, les phrases seules).
const MAX_WORDS: usize = 150;
const MAX_SENTENCES: usize = 30;
const MAX_HITS: usize = 16;
const MAX_LOUD: usize = 6;
const MAX_BEATS: usize = 16;
/// Éléments de la bibliothèque montrés au plus.
pub const MAX_LIBRARY: usize = 60;
/// Une personne qui compte : à l'image au moins sur cette part des images analysées.
const MIN_PRESENCE: f32 = 0.15;

/// Le genre d'un repère.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueKind {
    Clip,
    Sentence,
    Word,
    Hit,
    Loud,
    Beat,
}

/// Un instant mesuré de la sélection, sur la timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub id: String,
    pub kind: CueKind,
    /// Début, calé sur une image de la séquence.
    pub at: Flicks,
    /// Fin (phrase, mot), si elle a un sens.
    pub end: Option<Flicks>,
    /// Les mots dits (phrase, mot).
    pub text: Option<String>,
}

/// Une personne détectée sur le clip de référence.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub id: String,
    /// Numéro de la personne dans `faces::people`.
    pub person: usize,
    /// Centre moyen et largeur moyenne du visage (fractions de l'image du média).
    pub x: f32,
    pub w: f32,
    /// Part des images analysées où elle est là.
    pub presence: f32,
    /// Mouvement moyen de la bouche (qui parle).
    pub talk: f32,
}

/// Une zone du cadre de la séquence (fractions : centre et taille), quand aucune personne ne
/// convient (« le joueur », « le logo »).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Le sujet choisi.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    Person(Person),
    Area { id: String, area: Area },
}

/// Noms des neuf zones, de gauche à droite et de haut en bas.
const AREAS: [&str; 9] = [
    "top left",
    "top",
    "top right",
    "left",
    "center",
    "right",
    "bottom left",
    "bottom",
    "bottom right",
];

/// La zone `r<n>` (1 à 9) : le milieu d'une case d'une grille 3 × 3, un peu plus petite que la
/// case (un sujet, pas le tiers du cadre).
pub fn area(n: usize) -> Option<Area> {
    if !(1..=9).contains(&n) {
        return None;
    }
    let (col, row) = ((n - 1) % 3, (n - 1) / 3);
    Some(Area {
        x: (col as f64 + 0.5) / 3.0,
        y: (row as f64 + 0.5) / 3.0,
        w: 0.2,
        h: 0.28,
    })
}

/// Tout ce que la demande sait de la sélection.
pub struct Context {
    pub language: String,
    /// Clips sélectionnés trouvés dans la séquence active.
    pub clips: Vec<Clip>,
    /// Ceux qui se voient (pistes vidéo), dans l'ordre de la timeline.
    pub visual: Vec<ClipId>,
    /// Étendue de la sélection sur la timeline.
    pub start: Flicks,
    pub end: Flicks,
    pub cues: Vec<Cue>,
    /// Clip et média où les visages ont été cherchés, et ce qui a été trouvé.
    pub faces_of: Option<(ClipId, String, Faces)>,
    pub people: Vec<Person>,
    /// Pourquoi il n'y a pas de visages (pour le modèle), si c'est le cas.
    pub faces_note: Option<String>,
    /// La personne que les mots de la demande désignent (« de gauche », « qui parle »).
    pub from_words: Option<String>,
    pub library: Vec<LibraryItem>,
}

fn seconds_of(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

/// L'instant de la timeline qui montre la seconde `media_s` du média de `clip`, calé sur l'image
/// qui le contient ; `None` hors de la matière du clip.
fn on_timeline(sequence: &Sequence, clip: &Clip, media_s: f64) -> Option<Flicks> {
    let t = Flicks((media_s * FLICKS_PER_SECOND as f64).round() as i64);
    let (from, to) = clip.material_range();
    if t < from || t >= to {
        return None;
    }
    let at = clip.timeline_start + clip.local_at_source(t);
    let frame = at.to_frame_floor(sequence.fps);
    Some(Flicks::from_frame(frame, sequence.fps))
}

/// Un clip qui se voit : sur une piste vidéo, ni nul ni caméra.
pub fn shows_picture(sequence: &Sequence, clip: &Clip) -> bool {
    !matches!(clip.source, ClipSource::Null | ClipSource::Camera)
        && sequence
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Video && t.clips.iter().any(|c| c.id == clip.id))
}

pub fn gather(
    project: &Project,
    request: &EffectRequest,
    host: &dyn AgentHost,
) -> Result<Context, String> {
    let lang = request.language.as_str();
    let sequence = project
        .active()
        .ok_or_else(|| say(lang, "Aucune séquence ouverte.", "No sequence is open."))?;
    let mut clips: Vec<Clip> = Vec::new();
    for id in &request.clips {
        if let Some(c) = sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id.0 == *id)
            && !clips.iter().any(|k| k.id == c.id)
        {
            clips.push(c.clone());
        }
    }
    if clips.is_empty() {
        return Err(say(
            lang,
            "Sélectionne au moins un clip de la timeline.",
            "Select at least one clip on the timeline.",
        ));
    }
    clips.sort_by_key(|c| (c.timeline_start, c.id.0.clone()));
    let visual: Vec<ClipId> = clips
        .iter()
        .filter(|c| shows_picture(sequence, c))
        .map(|c| c.id.clone())
        .collect();
    let start = clips
        .iter()
        .map(|c| c.timeline_start)
        .min()
        .unwrap_or_default();
    let end = clips.iter().map(|c| c.end()).max().unwrap_or_default();

    let cues = cues(sequence, &clips, host);

    // Visages : sur le premier clip vidéo de média sélectionné (le cas courant : un seul).
    let mut faces_of = None;
    let mut faces_note = None;
    let reference = clips
        .iter()
        .find(|c| visual.contains(&c.id) && c.media().is_some());
    if let Some(clip) = reference
        && let Some(media) = clip.media()
    {
        let (from, to) = clip.material_range();
        match host.faces(&media.0, (from, to)) {
            Ok(found) => {
                faces_of = Some((clip.id.clone(), media.0.clone(), within(&found, from, to)))
            }
            Err(e) => faces_note = Some(e),
        }
    }
    let people = faces_of
        .as_ref()
        .map(|(_, _, f)| people_of(f))
        .unwrap_or_default();
    let from_words = subject_from_words(&request.prompt, &people).map(|i| people[i].id.clone());
    let mut library = host.library();
    library.truncate(MAX_LIBRARY);
    Ok(Context {
        language: request.language.clone(),
        clips,
        visual,
        start,
        end,
        cues,
        faces_of,
        people,
        faces_note,
        from_words,
        library,
    })
}

/// Les repères mesurés des clips sélectionnés.
fn cues(sequence: &Sequence, clips: &[Clip], host: &dyn AgentHost) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    for (n, c) in clips.iter().enumerate() {
        out.push(Cue {
            id: format!("c{}", n + 1),
            kind: CueKind::Clip,
            at: c.timeline_start,
            end: Some(c.end()),
            text: None,
        });
    }
    // Un clip vidéo et son son lié montrent les mêmes instants : un média par plage.
    let mut seen: Vec<(String, Flicks)> = Vec::new();
    let (mut sentences, mut words, mut hits, mut loud, mut beats) =
        (Vec::new(), 0usize, Vec::new(), Vec::new(), Vec::new());
    for clip in clips {
        let Some(media) = clip.media() else { continue };
        if seen.contains(&(media.0.clone(), clip.timeline_start)) {
            continue;
        }
        seen.push((media.0.clone(), clip.timeline_start));
        if let Some(transcript) = host.transcript(&media.0) {
            for segment in &transcript.segments {
                let Some(at) = on_timeline(sequence, clip, segment.start) else {
                    continue;
                };
                if sentences.len() >= MAX_SENTENCES {
                    break;
                }
                let end = on_timeline(sequence, clip, segment.end).unwrap_or(clip.end());
                let mut spoken = Vec::new();
                for w in &segment.words {
                    if words >= MAX_WORDS {
                        break;
                    }
                    if let Some(wat) = on_timeline(sequence, clip, w.start) {
                        let wend = on_timeline(sequence, clip, w.end).unwrap_or(end);
                        words += 1;
                        spoken.push(Cue {
                            id: format!("w{words}"),
                            kind: CueKind::Word,
                            at: wat,
                            end: Some(wend),
                            text: Some(w.text.trim().to_string()),
                        });
                    }
                }
                sentences.push((
                    Cue {
                        id: String::new(),
                        kind: CueKind::Sentence,
                        at,
                        end: Some(end),
                        text: Some(segment.text.trim().to_string()),
                    },
                    spoken,
                ));
            }
        }
        if let Some(s) = host.signals(&media.0) {
            for onset in &s.onsets {
                if let Some(at) = on_timeline(sequence, clip, *onset) {
                    hits.push(at);
                }
            }
            for (second, _) in signals::loud_moments(&s.loudness, MAX_LOUD) {
                if let Some(at) = on_timeline(sequence, clip, second as f64) {
                    loud.push(at);
                }
            }
            for span in &s.beats {
                if span.bpm <= 0.0 {
                    continue;
                }
                let step = 60.0 / f64::from(span.bpm);
                let mut t = span.start;
                while t < span.end && beats.len() < MAX_BEATS {
                    if let Some(at) = on_timeline(sequence, clip, t) {
                        beats.push(at);
                    }
                    t += step;
                }
            }
        }
    }
    for (n, (mut sentence, spoken)) in sentences.into_iter().enumerate() {
        sentence.id = format!("s{}", n + 1);
        out.push(sentence);
        out.extend(spoken);
    }
    hits.sort();
    hits.dedup();
    let hits = spread(&hits, MAX_HITS);
    for (n, at) in hits.into_iter().enumerate() {
        out.push(Cue {
            id: format!("h{}", n + 1),
            kind: CueKind::Hit,
            at,
            end: None,
            text: None,
        });
    }
    loud.sort();
    for (n, at) in loud.into_iter().enumerate() {
        out.push(Cue {
            id: format!("l{}", n + 1),
            kind: CueKind::Loud,
            at,
            end: None,
            text: None,
        });
    }
    for (n, at) in beats.into_iter().enumerate() {
        out.push(Cue {
            id: format!("b{}", n + 1),
            kind: CueKind::Beat,
            at,
            end: None,
            text: None,
        });
    }
    out
}

/// Au plus `count` valeurs prises à intervalles réguliers dans `values`.
fn spread(values: &[Flicks], count: usize) -> Vec<Flicks> {
    if values.len() <= count {
        return values.to_vec();
    }
    (0..count)
        .map(|i| values[i * values.len() / count])
        .collect()
}

/// Les images de `found` qui tombent dans `[from, to)` du média (la matière du clip). Un hôte
/// peut rendre plus (marge, cache du média entier) : une personne hors du clip ne doit ni
/// compter ni prendre un numéro.
pub fn within(found: &Faces, from: Flicks, to: Flicks) -> Faces {
    let step = FLICKS_PER_SECOND as f64 / found.rate.max(0.1);
    let len = found.frames.len() as i64;
    let first = (((from.0 - found.start) as f64 / step).ceil() as i64).clamp(0, len);
    let last = (((to.0 - found.start) as f64 / step).ceil() as i64).clamp(first, len);
    Faces {
        version: found.version,
        rate: found.rate,
        start: found.start + (first as f64 * step).round() as i64,
        frames: found.frames[first as usize..last as usize].to_vec(),
    }
}

/// Les personnes qui comptent, de gauche à droite.
fn people_of(found: &Faces) -> Vec<Person> {
    let frames = faces::people(found);
    let total = frames.len().max(1) as f32;
    let count = frames
        .iter()
        .flatten()
        .map(|(p, _)| p + 1)
        .max()
        .unwrap_or(0);
    let mut out = Vec::new();
    for person in 0..count {
        let seen: Vec<&faces::Face> = frames
            .iter()
            .flatten()
            .filter(|(p, _)| *p == person)
            .map(|(_, f)| f)
            .collect();
        let n = seen.len() as f32;
        if n / total < MIN_PRESENCE {
            continue;
        }
        out.push(Person {
            id: String::new(),
            person,
            x: seen.iter().map(|f| f.x).sum::<f32>() / n,
            w: seen.iter().map(|f| f.w).sum::<f32>() / n,
            presence: n / total,
            talk: seen.iter().map(|f| f.talk).sum::<f32>() / n,
        });
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    for (n, p) in out.iter_mut().enumerate() {
        p.id = format!("p{}", n + 1);
    }
    out
}

/// La personne que désignent les mots de la demande : à gauche, à droite, au milieu, ou celle
/// qui parle. Index dans `people` ; `None` si les mots ne disent rien de tel.
pub fn subject_from_words(prompt: &str, people: &[Person]) -> Option<usize> {
    if people.is_empty() {
        return None;
    }
    let text = prompt.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let by = |key: &dyn Fn(&Person) -> f32| {
        people
            .iter()
            .enumerate()
            .min_by(|a, b| key(a.1).total_cmp(&key(b.1)))
            .map(|(i, _)| i)
    };
    if has(&["gauche", "left"]) {
        return by(&|p| p.x);
    }
    if has(&["droite", "right"]) {
        return by(&|p| -p.x);
    }
    if has(&["milieu", "centre", "center", "middle"]) {
        return by(&|p| (p.x - 0.5).abs());
    }
    if has(&["qui parle", "parle", "speaker", "speaking", "talking"]) {
        return by(&|p| -p.talk);
    }
    None
}

impl Context {
    pub fn cue(&self, id: &str) -> Option<&Cue> {
        self.cues.iter().find(|c| c.id == id)
    }

    /// Le premier repère du genre qui va au gabarit, sinon d'un genre voisin, sinon le début.
    pub fn default_cue(&self, kind: &str) -> Option<&Cue> {
        let order: &[CueKind] = match kind {
            "hit" => &[CueKind::Hit, CueKind::Loud, CueKind::Word, CueKind::Clip],
            "beat" => &[CueKind::Beat, CueKind::Hit, CueKind::Clip],
            "word" => &[CueKind::Word, CueKind::Sentence, CueKind::Clip],
            "sentence" => &[CueKind::Sentence, CueKind::Clip],
            _ => &[CueKind::Clip],
        };
        order
            .iter()
            .find_map(|k| self.cues.iter().find(|c| c.kind == *k))
    }

    /// Les (numéro, genre) des éléments de la bibliothèque.
    pub fn library_kinds(&self) -> Vec<(usize, String)> {
        self.library
            .iter()
            .enumerate()
            .map(|(i, item)| (i + 1, item.kind.clone()))
            .collect()
    }

    /// Le texte compact donné au modèle.
    pub fn render(&self, project: &Project, request: &EffectRequest) -> String {
        let Some(sequence) = project.active() else {
            return String::new();
        };
        let at = |f: Flicks| format!("{:.2}", seconds_of(f - self.start).max(0.0));
        let shape = if sequence.height > sequence.width {
            "vertical"
        } else {
            "landscape"
        };
        let mut out = format!(
            "Request: {}\nInterface language: {}\n\nSelection: {} clip(s), {:.1} s, frame {}x{} \
            ({shape}).\n",
            request.prompt.trim(),
            request.language,
            self.clips.len(),
            seconds_of(self.end - self.start),
            sequence.width,
            sequence.height
        );
        out.push_str("\nCues (seconds from the selection start; cite the id):\n");
        let mut line = String::new();
        for cue in &self.cues {
            match cue.kind {
                CueKind::Clip => out.push_str(&format!(
                    "{} {} start of clip {}{}\n",
                    cue.id,
                    at(cue.at),
                    &cue.id[1..],
                    self.clip_name(project, &cue.id)
                )),
                CueKind::Sentence => {
                    if !line.is_empty() {
                        out.push_str(&line);
                        out.push('\n');
                    }
                    line = format!(
                        "{} {}-{} «{}»:",
                        cue.id,
                        at(cue.at),
                        at(cue.end.unwrap_or(cue.at)),
                        cue.text.clone().unwrap_or_default()
                    );
                }
                CueKind::Word => line.push_str(&format!(
                    " {} {} {} |",
                    cue.id,
                    at(cue.at),
                    cue.text.clone().unwrap_or_default()
                )),
                CueKind::Hit | CueKind::Loud | CueKind::Beat => {
                    if !line.is_empty() {
                        out.push_str(&line);
                        out.push('\n');
                        line.clear();
                    }
                    let what = match cue.kind {
                        CueKind::Hit => "sound hit",
                        CueKind::Loud => "loud peak",
                        _ => "beat",
                    };
                    out.push_str(&format!("{} {} {what}\n", cue.id, at(cue.at)));
                }
            }
        }
        if !line.is_empty() {
            out.push_str(&line);
            out.push('\n');
        }
        if self.people.is_empty() {
            let why = self
                .faces_note
                .clone()
                .unwrap_or_else(|| "nobody detected".into());
            out.push_str(&format!("\nPeople: none ({why}).\n"));
        } else {
            out.push_str("\nPeople (face detection, left to right):\n");
            let most_talk = self.people.iter().map(|p| p.talk).fold(f32::MIN, f32::max);
            for p in &self.people {
                let side = if p.x < 0.4 {
                    "left"
                } else if p.x > 0.6 {
                    "right"
                } else {
                    "middle"
                };
                let speaks = if self.people.len() > 1 && p.talk >= most_talk {
                    ", speaks the most"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "{} {side}, face {:.0}% of the width, on screen {:.0}% of the time{speaks}\n",
                    p.id,
                    p.w * 100.0,
                    p.presence * 100.0
                ));
            }
            if let Some(id) = &self.from_words {
                out.push_str(&format!("The request's words point to {id}.\n"));
            }
        }
        out.push_str("Areas of the frame (a subject that is not a person): ");
        let areas: Vec<String> = AREAS
            .iter()
            .enumerate()
            .map(|(i, name)| format!("r{} {name}", i + 1))
            .collect();
        out.push_str(&areas.join(", "));
        out.push('\n');
        if !self.library.is_empty() {
            out.push_str("\nThe user's library (cite as L1, L2…):\n");
            for (i, item) in self.library.iter().enumerate() {
                let length = item
                    .duration_s
                    .map(|d| format!(" {d:.1} s"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "L{} «{}» {}{length}\n",
                    i + 1,
                    item.name,
                    item.kind
                ));
            }
        }
        if request.variant > 0 {
            out.push_str(&format!(
                "\nThe user asked for ANOTHER version (version {}): give 2 or 3 options with \
                different templates or clearly different settings.\n",
                request.variant + 1
            ));
        }
        out
    }

    /// « «nom du fichier» » d'un clip `c<n>`, s'il a un média.
    fn clip_name(&self, project: &Project, cue_id: &str) -> String {
        let n: usize = cue_id[1..].parse().unwrap_or(0);
        let Some(clip) = n.checked_sub(1).and_then(|i| self.clips.get(i)) else {
            return String::new();
        };
        let kind = match clip.source {
            ClipSource::Text(_) => " (text)".to_string(),
            ClipSource::Shape(_) => " (shape)".to_string(),
            _ => String::new(),
        };
        let name = clip
            .media()
            .and_then(|m| project.asset(m))
            .map(|a| {
                let file = a.path.rsplit(['/', '\\']).next().unwrap_or(&a.path);
                format!(" «{file}»")
            })
            .unwrap_or_default();
        format!("{name}{kind}")
    }
}
