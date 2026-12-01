//! « Qui parle » SANS modèle (manques TikTok, P2 §7) : quand chaque personne a son micro (une piste
//! audio par personne), le locuteur est la piste la plus forte au-dessus de son propre bruit.
//! Un calcul de volumes, rien d'autre : pas de diarisation, tourne sur n'importe quel PC.
//!
//! - `turns` (fonction pure) : les tours de parole à partir des volumes de N micros alignés ;
//! - `build` : l'outil `cut_to_speaker` de Bob et du MCP, qui coupe les caméras sur ces tours et
//!   ne montre que celle de la personne qui parle (les autres passent à une opacité de 0).
//!
//! Anti-yoyo : un changement de locuteur n'est confirmé qu'après `hold` secondes de domination
//! continue, mais la coupe est posée au DÉBUT de cette domination (pas en retard). Écart minimal
//! de `margin_db` sur le micro voisin (un micro capte le voisin) ; un plan dure au moins
//! `min_turn` secondes.

use crate::llm::ToolDef;
use crate::signals::LEVEL_RATE;
use crate::transcript::Word;
use editor_core::Flicks;
use editor_core::command::{Command, SetClipProp, SplitClip};
use editor_core::ids::ClipId;
use editor_core::model::{Clip, ClipSource, PropPath, PropValue, Sequence, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

/// Nom de l'outil.
pub const CUT_TO_SPEAKER: &str = "cut_to_speaker";

/// Seuil de parole maximal (dBFS) : un micro qui parle presque tout le temps a un « bruit de fond »
/// qui est déjà de la voix, il ne doit pas l'empêcher de passer.
const SPEECH_CEILING_DB: f32 = -35.0;

/// Niveau sous lequel une valeur n'est pas du son mesuré (hors du clip du micro).
const NO_SOUND_DB: f32 = -89.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Durée de domination continue qui confirme un changement de locuteur (secondes).
    pub hold: f64,
    /// Durée minimale d'un plan (secondes).
    pub min_turn: f64,
    /// Écart minimal entre le micro le plus fort et le suivant (dB).
    pub margin_db: f32,
    /// Écart au bruit de fond du micro (son 5e centile) pour compter comme de la parole (dB).
    pub speech_db: f32,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            hold: 0.8,
            min_turn: 2.0,
            margin_db: 6.0,
            speech_db: 10.0,
        }
    }
}

/// Un tour de parole : `[start, end)` en secondes depuis le début de la grille, micro `speaker`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub start: f64,
    pub end: f64,
    pub speaker: usize,
}

/// Le niveau du bruit de fond d'un micro : son 5e centile (hors des passages sans son).
fn noise_floor(levels: &[f32]) -> f32 {
    let mut heard: Vec<f32> = levels
        .iter()
        .copied()
        .filter(|l| *l > NO_SOUND_DB)
        .collect();
    if heard.is_empty() {
        return 0.0;
    }
    heard.sort_by(f32::total_cmp);
    heard[heard.len() / 20]
}

/// Les tours de parole. `levels[i][k]` : volume (dBFS) du micro `i` au pas `k` (`step` secondes),
/// `NO_SOUND_DB` ou moins là où le micro n'a pas de clip. Les micros ont tous la même longueur.
pub fn turns(levels: &[Vec<f32>], step: f64, params: &Params) -> Vec<Turn> {
    let steps = levels.iter().map(Vec::len).min().unwrap_or(0);
    if levels.len() < 2 || steps == 0 {
        return Vec::new();
    }
    let floors: Vec<f32> = levels.iter().map(|l| noise_floor(l)).collect();
    let hold_steps = ((params.hold / step).round() as usize).max(1);
    // Le micro qui domine à chaque pas : le plus fort, au-dessus de son bruit ET net sur les autres.
    let winners: Vec<Option<usize>> = (0..steps)
        .map(|k| {
            let mut ranked: Vec<(usize, f32)> =
                levels.iter().enumerate().map(|(i, l)| (i, l[k])).collect();
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
            let (best, level) = ranked[0];
            let clear = level - ranked[1].1 >= params.margin_db;
            (level > NO_SOUND_DB
                && level > (floors[best] + params.speech_db).min(SPEECH_CEILING_DB)
                && clear)
                .then_some(best)
        })
        .collect();
    // (pas de début, micro) de chaque tour confirmé.
    let mut starts: Vec<(usize, usize)> = Vec::new();
    // (micro, pas depuis lequel il domine) : le changement attend `hold_steps` pas.
    let mut candidate: Option<(usize, usize)> = None;
    for (k, winner) in winners.iter().enumerate() {
        let current = starts.last().map(|s| s.1);
        match *winner {
            Some(s) if Some(s) != current => {
                let since = match candidate {
                    Some((c, since)) if c == s => since,
                    _ => k,
                };
                candidate = Some((s, since));
                if k + 1 - since >= hold_steps {
                    // Le premier locuteur est montré dès le début ; les suivants dès qu'ils dominent.
                    starts.push((if current.is_none() { 0 } else { since }, s));
                    candidate = None;
                }
            }
            // Le locuteur courant parle encore, ou personne ne domine : on garde le plan.
            _ => candidate = None,
        }
    }
    let mut out: Vec<Turn> = starts
        .iter()
        .enumerate()
        .map(|(n, (from, speaker))| Turn {
            start: *from as f64 * step,
            end: starts.get(n + 1).map_or(steps, |next| next.0) as f64 * step,
            speaker: *speaker,
        })
        .collect();
    merge_short(&mut out, params.min_turn);
    out
}

/// Fusionne un plan trop court dans le précédent (le suivant pour le premier), puis les voisins
/// du même micro.
fn merge_short(turns: &mut Vec<Turn>, min_turn: f64) {
    while turns.len() > 1 {
        let Some(short) = turns.iter().position(|t| t.end - t.start < min_turn) else {
            break;
        };
        if short == 0 {
            turns[1].start = turns[0].start;
            turns.remove(0);
        } else {
            turns[short - 1].end = turns[short].end;
            turns.remove(short);
        }
        let mut n = 1;
        while n < turns.len() {
            if turns[n].speaker == turns[n - 1].speaker {
                turns[n - 1].end = turns[n].end;
                turns.remove(n);
            } else {
                n += 1;
            }
        }
    }
}

/// Grille commune des micros : un volume par dixième de seconde, de l'ouverture du premier micro
/// à la fin du dernier ; un micro sans clip à cet instant est muet. Rend (origine, pas en
/// secondes, volumes par micro).
fn level_grid(
    mics: &[&Clip],
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(Flicks, f64, Vec<Vec<f32>>), String> {
    let origin = mics
        .iter()
        .map(|c| c.timeline_start)
        .min()
        .unwrap_or(Flicks::ZERO);
    let end = mics.iter().map(|c| c.end()).max().unwrap_or(Flicks::ZERO);
    let step = 1.0 / LEVEL_RATE as f64;
    let steps = (seconds(end - origin) / step).floor() as usize;
    let mut grid: Vec<Vec<f32>> = Vec::new();
    for mic in mics {
        let media = mic.media().ok_or("a mic clip has no media")?;
        let measured = levels(&media.0).filter(|l| !l.is_empty()).ok_or_else(|| {
            format!(
                "the sound of the media of `{}` is still being measured in the background \
                (about 30 s per 10 min of HD media): say so; the user asks again once it is done",
                mic.id
            )
        })?;
        grid.push(
            (0..steps)
                .map(|k| {
                    let at = origin + flicks(k as f64 * step);
                    if at < mic.timeline_start || at >= mic.end() {
                        return NO_SOUND_DB - 1.0;
                    }
                    let source = seconds(mic.source_time_at(at - mic.timeline_start));
                    let index = (source * LEVEL_RATE as f64).floor().max(0.0) as usize;
                    measured.get(index).copied().unwrap_or(NO_SOUND_DB - 1.0)
                })
                .collect(),
        );
    }
    Ok((origin, step, grid))
}

/// Qui parle sur la timeline, d'après les micros : sert au recadrage sur le visage
/// (`reframe.rs`) quand chaque personne a son micro. Un seul micro n'en donne pas.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    /// Début de la grille des tours, en secondes de timeline.
    pub origin: f64,
    pub turns: Vec<Turn>,
    /// Nombre de micros (l'indice d'un tour est celui du micro dans `mics`).
    pub mics: usize,
}

impl Voice {
    /// Le micro qui parle à `at` (secondes de timeline), `None` si personne ne domine.
    pub fn speaker_at(&self, at: f64) -> Option<usize> {
        let t = at - self.origin;
        self.turns
            .iter()
            .find(|turn| t >= turn.start && t < turn.end)
            .map(|turn| turn.speaker)
    }
}

/// Les tours de parole des micros `mic_ids` (clips audio, du plus à gauche au plus à droite de
/// l'image, voir `faces::follow`). Moins de deux micros ou aucun tour net : `Ok(None)`, le
/// recadrage retombe sur le mouvement des lèvres.
pub fn voice_of(
    sequence: &Sequence,
    mic_ids: &[String],
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<Option<Voice>, String> {
    if mic_ids.len() < 2 {
        return Ok(None);
    }
    let mut mics: Vec<&Clip> = Vec::new();
    for id in mic_ids {
        let (_, clip) = find(sequence, id).ok_or_else(|| format!("unknown clip `{id}`"))?;
        if clip.props.reversed {
            return Err(format!("clip `{id}` plays backwards"));
        }
        mics.push(clip);
    }
    let (origin, step, grid) = level_grid(&mics, levels)?;
    let turns = turns(&grid, step, &Params::default());
    Ok((!turns.is_empty()).then(|| Voice {
        origin: seconds(origin),
        turns,
        mics: mics.len(),
    }))
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: CUT_TO_SPEAKER.into(),
        description: "Cut the cameras to whoever speaks, one mic (audio clip) per person.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "mics": {"type": "array", "items": {"type": "string"}},
                "cameras": {"type": "array", "items": {"type": "string"},
                    "description": "Video clips, mics order; default: linked to each mic"},
                "hold_s": {"type": "number"},
                "min_shot_s": {"type": "number"}
            },
            "required": ["mics"]
        }),
    }
}

fn find<'a>(sequence: &'a Sequence, id: &str) -> Option<(TrackKind, &'a Clip)> {
    sequence
        .tracks
        .iter()
        .find_map(|t| t.clips.iter().find(|c| c.id.0 == id).map(|c| (t.kind, c)))
}

fn seconds(t: Flicks) -> f64 {
    t.0 as f64 / FLICKS_PER_SECOND as f64
}

fn flicks(seconds: f64) -> Flicks {
    Flicks((seconds * FLICKS_PER_SECOND as f64).round() as i64)
}

/// Pose le début d'un tour sur le premier mot du nouveau locuteur (le plus proche à ±0,5 s dans
/// son micro), pour couper sur la parole et non quelques dixièmes avant.
fn snap_to_word(mic: &Clip, at: f64, words: &[Word]) -> f64 {
    let local = flicks(at) - mic.timeline_start;
    let source = seconds(mic.source_time_at(local));
    let Some(word) = words
        .iter()
        .filter(|w| (w.start - source).abs() <= 0.5)
        .min_by(|a, b| {
            (a.start - source)
                .abs()
                .total_cmp(&(b.start - source).abs())
        })
    else {
        return at;
    };
    seconds(mic.timeline_start + mic.local_at_source(flicks(word.start)))
}

/// Les clips que l'entrée nomme dans `key`, dans l'ordre.
fn ids(input: &Value, key: &str) -> Option<Vec<String>> {
    input.get(key).and_then(Value::as_array).map(|list| {
        list.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

/// Les caméras : celles de `cameras`, sinon le clip vidéo lié à chaque micro.
fn cameras_of<'a>(
    sequence: &'a Sequence,
    input: &Value,
    mics: &[&Clip],
) -> Result<Vec<&'a Clip>, String> {
    let mut cameras = Vec::new();
    match ids(input, "cameras").filter(|l| !l.is_empty()) {
        Some(list) => {
            if list.len() != mics.len() {
                return Err("`cameras` must have one clip per mic, in the same order".into());
            }
            for id in &list {
                let (kind, clip) =
                    find(sequence, id).ok_or_else(|| format!("unknown clip `{id}`"))?;
                if kind != TrackKind::Video || matches!(clip.source, ClipSource::Group(..)) {
                    return Err(format!("`{id}` is not a video clip"));
                }
                cameras.push(clip);
            }
        }
        None => {
            for mic in mics {
                let camera = sequence
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Video)
                    .flat_map(|t| t.clips.iter())
                    .find(|c| mic.link.is_some() && c.link == mic.link)
                    .ok_or_else(|| {
                        format!(
                            "mic `{}` has no linked video clip: give `cameras` (one video clip \
                            per mic, same order)",
                            mic.id
                        )
                    })?;
                cameras.push(camera);
            }
        }
    }
    Ok(cameras)
}

/// Les commandes de `cut_to_speaker`. `levels(média)` : volumes par dixième de seconde
/// (`Signals.levels`) ; `words(média)` : mots du transcript. Rend le libellé, les commandes et
/// un résumé court des tours.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<(String, Vec<Value>, String), String> {
    let fps = sequence.fps;
    let mic_ids = ids(input, "mics").filter(|m| m.len() >= 2).ok_or(
        "`mics`: at least 2 audio clip ids, one per person (a single mic cannot tell who speaks)",
    )?;
    let mut mics: Vec<&Clip> = Vec::new();
    for id in &mic_ids {
        let (_, clip) = find(sequence, id).ok_or_else(|| format!("unknown clip `{id}`"))?;
        if clip.props.reversed {
            return Err(format!("clip `{id}` plays backwards"));
        }
        mics.push(clip);
    }
    let cameras = cameras_of(sequence, input, &mics)?;
    let (origin, step, grid) = level_grid(&mics, levels)?;
    let mut params = Params::default();
    if let Some(v) = input.get("hold_s").and_then(Value::as_f64) {
        params.hold = v.clamp(0.2, 5.0);
    }
    if let Some(v) = input.get("min_shot_s").and_then(Value::as_f64) {
        params.min_turn = v.clamp(0.5, 30.0);
    }
    let found = turns(&grid, step, &params);
    if found.len() < 2 {
        return Err("a single speaker (or no clear speech) in these mics: nothing to cut".into());
    }
    // Début de chaque tour (sauf le premier) en images de la séquence, calé sur le premier mot.
    let origin_s = seconds(origin);
    let mut boundaries: Vec<(i64, usize)> = Vec::new();
    for turn in &found[1..] {
        let mic = mics[turn.speaker];
        let at = origin_s + turn.start;
        let at = mic
            .media()
            .and_then(|m| words(&m.0))
            .map_or(at, |w| snap_to_word(mic, at, &w));
        boundaries.push((flicks(at).to_frame_nearest(fps), turn.speaker));
    }
    boundaries.dedup_by_key(|b| b.0);
    let speaker_at = |frame: i64| {
        boundaries
            .iter()
            .rev()
            .find(|(f, _)| *f <= frame)
            .map_or(found[0].speaker, |b| b.1)
    };
    let to_json = |c: Command| serde_json::to_value(c).map_err(|e| e.to_string());
    let mut commands: Vec<Value> = Vec::new();
    let mut hidden: Vec<ClipId> = Vec::new();
    let mut counter = 0;
    for (i, camera) in cameras.iter().enumerate() {
        let first = camera.timeline_start.to_frame_nearest(fps);
        let last = camera.end().to_frame_nearest(fps);
        // On coupe toujours le morceau de droite : la coupe suivante vise le nouveau morceau.
        let mut piece = camera.id.clone();
        let mut piece_start = first;
        let inside: Vec<i64> = boundaries
            .iter()
            .map(|b| b.0)
            .filter(|f| *f > first && *f < last)
            .collect();
        for cut in inside.iter().chain(std::iter::once(&last)) {
            if speaker_at((piece_start + cut) / 2) != i {
                hidden.push(piece.clone());
            }
            if *cut < last {
                counter += 1;
                let new_id = ClipId(format!("{id_prefix}-spk.{counter}"));
                commands.push(to_json(Command::SplitClip(SplitClip {
                    clip: piece.clone(),
                    at: Flicks::from_frame(*cut, fps),
                    new_id: new_id.clone(),
                }))?);
                piece = new_id;
                piece_start = *cut;
            }
        }
    }
    for clip in hidden {
        commands.push(to_json(Command::SetClipProp(SetClipProp {
            clip,
            prop: PropPath::Opacity,
            value: PropValue::Number(0.0),
        }))?);
    }
    let summary = found
        .iter()
        .map(|t| {
            let frame = flicks(origin_s + t.start).to_frame_nearest(fps);
            format!("{}@{frame}f", t.speaker)
        })
        .collect::<Vec<_>>()
        .join(" ");
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Caméra sur celui qui parle")
        .to_string();
    Ok((label, commands, summary))
}

/// Ce que Bob lit après un `cut_to_speaker` valide.
pub fn summary(turns: &str, commands: &[Value]) -> String {
    let cuts = commands.iter().filter(|c| c["type"] == "SplitClip").count();
    format!(
        "Valid. Shown to the user as a preview: {cuts} camera split(s). Turns (mic index @ start \
        frame): {turns}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux micros, un pas de 0,1 s : `a` parle de `0` à `b_from`, `b` ensuite ; chacun capte
    /// l'autre 20 dB plus bas, plus un bruit de fond à -60.
    fn two_speakers(secs: usize, switches: &[(f64, usize)]) -> Vec<Vec<f32>> {
        let n = secs * 10;
        let mut mics = vec![vec![-60.0; n]; 2];
        for k in 0..n {
            let t = k as f64 / 10.0;
            let who = switches
                .iter()
                .rev()
                .find(|(at, _)| *at <= t)
                .map_or(0, |s| s.1);
            mics[who][k] = -20.0;
            mics[1 - who][k] = -40.0;
        }
        mics
    }

    #[test]
    fn the_louder_mic_is_the_speaker_and_the_cut_lands_where_they_start() {
        let found = turns(
            &two_speakers(20, &[(0.0, 0), (8.0, 1)]),
            0.1,
            &Params::default(),
        );
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].speaker, 0);
        assert_eq!(found[1].speaker, 1);
        assert!((found[1].start - 8.0).abs() < 0.11, "{found:?}");
        assert!((found[1].end - 20.0).abs() < 0.11);
    }

    #[test]
    fn a_brief_interjection_does_not_flip_the_camera() {
        // « Mmh » de 0,4 s de l'autre : sous le maintien, aucun changement.
        let mut mics = two_speakers(20, &[(0.0, 0)]);
        for k in 100..104 {
            mics[1][k] = -20.0;
            mics[0][k] = -40.0;
        }
        let found = turns(&mics, 0.1, &Params::default());
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn a_turn_shorter_than_the_minimum_shot_is_absorbed() {
        // L'autre parle 1,2 s (au-delà du maintien, sous 2 s de plan minimum).
        let found = turns(
            &two_speakers(30, &[(0.0, 0), (10.0, 1), (11.2, 0)]),
            0.1,
            &Params::default(),
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].end - 30.0).abs() < 0.11);
    }

    #[test]
    fn two_mics_equally_loud_keep_the_current_shot() {
        // Rires et chevauchement : écart sous 6 dB, personne ne prend le plan.
        let mut mics = two_speakers(20, &[(0.0, 0)]);
        for k in 80..200 {
            mics[1][k] = -22.0;
            mics[0][k] = -20.0;
        }
        let found = turns(&mics, 0.1, &Params::default());
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn the_voice_names_the_mic_that_speaks_at_a_timeline_instant() {
        let found = turns(
            &two_speakers(20, &[(0.0, 0), (8.0, 1)]),
            0.1,
            &Params::default(),
        );
        let voice = Voice {
            origin: 10.0,
            turns: found,
            mics: 2,
        };
        assert_eq!(voice.speaker_at(12.0), Some(0));
        assert_eq!(voice.speaker_at(25.0), Some(1));
        assert_eq!(voice.speaker_at(5.0), None);
        assert_eq!(voice.speaker_at(31.0), None);
    }
    #[test]
    fn silence_everywhere_gives_no_turn() {
        assert!(turns(&vec![vec![-60.0; 200]; 2], 0.1, &Params::default()).is_empty());
    }

    #[test]
    fn a_single_mic_cannot_tell_who_speaks() {
        assert!(turns(&[vec![-20.0; 200]], 0.1, &Params::default()).is_empty());
    }
}
