//! Ordre des pistes pour ce que Bob ajoute (0.6.3). La piste d'index 0 est la plus haute à l'écran
//! et la dernière dessinée (`playback::video_layers_at`) ; `AddTrack` sans `index` range une piste
//! vidéo APRÈS les autres, donc sous elles. Un titre, une forme, une image, un groupe, un calque
//! d'effets ou une caméra posés sur cette piste se retrouvaient cachés sous la vidéo.
//!
//! Garantie déterministe, en Rust, pour toute transaction écrite par le modèle (agent et MCP) :
//! `fix` simule les commandes une à une ; un clip graphique AJOUTÉ qui serait sous un clip qu'il
//! doit recouvrir passe sur une piste libre au-dessus, ou sur une piste neuve tout en haut (ou
//! la piste que la transaction vient de créer est remontée). Les pistes de l'utilisateur ne sont
//! jamais réordonnées : on n'insère que des pistes neuves. Si ce n'est pas possible, `Err` dit à
//! Bob quoi faire.

use editor_core::command::{AddTrack, Command};
use editor_core::ids::{ClipId, TrackId};
use editor_core::model::{Clip, ClipSource, MediaKind, Project, Sequence, Track, TrackKind};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};

/// Ce que le clip doit recouvrir : décide quels clips comptent comme « dessous ».
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// Texte ou forme : au-dessus des vidéos et des images.
    Overlay,
    /// Image fixe (logo, SVG) : au-dessus des vidéos seulement.
    Picture,
    /// Groupe : au-dessus des vidéos et des images, sous ses enfants.
    Group,
    /// Caméra, calque d'effets : au-dessus de tout ce qu'ils cadrent ou modifient.
    Layer,
}

/// Un clip graphique sous quelque chose qu'il doit recouvrir.
struct Hidden {
    /// Index de sa piste.
    track: usize,
    /// Index de la piste la plus haute qui le recouvre.
    over: usize,
    role: Role,
    start: Flicks,
    end: Flicks,
}

fn role_of(project: &Project, clip: &Clip) -> Option<Role> {
    match &clip.source {
        ClipSource::Text(_) | ClipSource::Shape(_) => Some(Role::Overlay),
        ClipSource::Group(_) => Some(Role::Group),
        ClipSource::Camera | ClipSource::Adjustment => Some(Role::Layer),
        ClipSource::Media { id } => {
            let kind = project
                .media
                .iter()
                .find(|m| &m.id == id)
                .and_then(|m| m.info.as_ref())
                .map(|i| i.kind);
            (kind == Some(MediaKind::Image)).then_some(Role::Picture)
        }
        ClipSource::Null => None,
    }
}

/// `other` cache-t-il (ou doit-il être recouvert par) un clip de rôle `role` ?
fn is_covered_by(project: &Project, role: Role, other: &Clip) -> bool {
    match (&other.source, role) {
        (ClipSource::Media { id }, _) => {
            let kind = project
                .media
                .iter()
                .find(|m| &m.id == id)
                .and_then(|m| m.info.as_ref())
                .map(|i| i.kind);
            match kind {
                Some(MediaKind::Video) => true,
                Some(MediaKind::Image) => role != Role::Picture,
                _ => false,
            }
        }
        (ClipSource::Text(_) | ClipSource::Shape(_) | ClipSource::Group(_), Role::Layer) => true,
        _ => false,
    }
}

/// Le clip `clip` de la piste `index` est-il sous un clip qu'il doit recouvrir ?
fn hidden(project: &Project, seq: &Sequence, index: usize, clip: &Clip) -> Option<Hidden> {
    let role = role_of(project, clip)?;
    if !clip.enabled || seq.tracks[index].muted {
        return None;
    }
    let (start, end) = (clip.timeline_start, clip.end());
    let over = seq
        .tracks
        .iter()
        .enumerate()
        .take(index)
        .filter(|(_, t)| t.kind == TrackKind::Video && !t.muted)
        .find(|(_, t)| {
            t.clips.iter().any(|c| {
                c.enabled
                    && c.timeline_start < end
                    && c.end() > start
                    && is_covered_by(project, role, c)
            })
        })
        .map(|(i, _)| i)?;
    // Un groupe dont les enfants sont eux-mêmes sous la vidéo : rien à corriger côté groupe.
    if role == Role::Group && lowest_child(seq, &clip.id).is_some_and(|l| l >= over) {
        return None;
    }
    Some(Hidden {
        track: index,
        over,
        role,
        start,
        end,
    })
}

fn find<'a>(seq: &'a Sequence, id: &ClipId) -> Option<(usize, &'a Clip)> {
    seq.tracks
        .iter()
        .enumerate()
        .find_map(|(i, t)| t.clips.iter().find(|c| &c.id == id).map(|c| (i, c)))
}

/// Le clip qu'ajoute une commande de pose, et la piste visée.
fn added(command: &Command) -> Option<(&ClipId, &TrackId)> {
    match command {
        Command::AddTextClip(c) => Some((&c.id, &c.track)),
        Command::AddShape(c) => Some((&c.id, &c.track)),
        Command::AddGroup(c) => Some((&c.id, &c.track)),
        Command::AddAdjustmentLayer(c) => Some((&c.id, &c.track)),
        Command::AddCamera(c) => Some((&c.id, &c.track)),
        Command::AddClip(c) => Some((&c.id, &c.track)),
        _ => None,
    }
}

fn set_track(command: &mut Command, to: TrackId) {
    match command {
        Command::AddTextClip(c) => c.track = to,
        Command::AddShape(c) => c.track = to,
        Command::AddGroup(c) => c.track = to,
        Command::AddAdjustmentLayer(c) => c.track = to,
        Command::AddCamera(c) => c.track = to,
        Command::AddClip(c) => c.track = to,
        _ => {}
    }
}

fn apply_one(project: &Project, command: &Command) -> Option<Project> {
    let tx = Transaction {
        label: String::new(),
        origin: Origin::Ai,
        commands: vec![command.clone()],
    };
    apply_transaction(project, &tx).ok().map(|a| a.project)
}

/// Premier clip ajouté caché : sa commande, l'état AVANT chaque commande jusque-là, le constat.
struct Found {
    at: usize,
    id: ClipId,
    hidden: Hidden,
    /// États avant chaque commande, de 0 à `at` compris.
    before: Vec<Project>,
    /// Après la commande `at`.
    after: Project,
}

fn first_hidden(project: &Project, commands: &[Command]) -> Option<Found> {
    let mut state = project.clone();
    let mut before = Vec::new();
    for (at, command) in commands.iter().enumerate() {
        before.push(state.clone());
        // Une commande qui échoue sera refusée par la validation, avec son propre message.
        let next = apply_one(&state, command)?;
        if let Some((id, _)) = added(command) {
            let seq = next.active()?;
            if let Some((index, clip)) = find(seq, id)
                && let Some(hidden) = hidden(&next, seq, index, clip)
            {
                return Some(Found {
                    at,
                    id: id.clone(),
                    hidden,
                    before,
                    after: next,
                });
            }
        }
        state = next;
    }
    None
}

fn track_name(seq: &Sequence, index: usize) -> String {
    seq.tracks[index].name.clone()
}

/// Position, dans `seq`, de la piste d'id `id`.
fn position(seq: &Sequence, id: &TrackId) -> Option<usize> {
    seq.tracks.iter().position(|t| &t.id == id)
}

/// Une piste vidéo libre entre `lo` (exclu) et `over` (exclu) sur `start..end`, la plus basse.
fn free_track(
    seq: &Sequence,
    lo: Option<usize>,
    over: usize,
    start: Flicks,
    end: Flicks,
) -> Option<&Track> {
    let free = |t: &Track| {
        t.kind == TrackKind::Video
            && !t.locked
            && !t.muted
            && t.clips
                .iter()
                .all(|c| c.timeline_start >= end || c.end() <= start)
    };
    (lo.map_or(0, |l| l + 1)..over)
        .rev()
        .map(|i| &seq.tracks[i])
        .find(|t| free(t))
}

/// La piste la plus basse parmi celles des enfants d'un groupe (le groupe doit passer dessous).
fn lowest_child(seq: &Sequence, group: &ClipId) -> Option<usize> {
    seq.tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.clips
                .iter()
                .any(|c| c.props.parent.as_ref() == Some(group))
        })
        .map(|(i, _)| i)
        .max()
}

/// Garantit qu'aucun clip graphique AJOUTÉ par `commands` n'est caché sous une vidéo. Rend les
/// commandes corrigées et une phrase par correction pour Bob.
pub fn fix(
    project: &Project,
    commands: Vec<Command>,
) -> Result<(Vec<Command>, Vec<String>), String> {
    let mut commands = commands;
    let mut notes = Vec::new();
    // Une correction par tour ; chacune règle un clip, donc la boucle se termine vite.
    for _ in 0..64 {
        let Some(found) = first_hidden(project, &commands) else {
            return finish(project, commands, notes);
        };
        let seq = found.after.active().ok_or("no active sequence")?;
        let h = &found.hidden;
        let lo = (h.role == Role::Group)
            .then(|| lowest_child(seq, &found.id))
            .flatten();
        let current = seq.tracks[h.track].id.clone();
        let over_id = seq.tracks[h.over].id.clone();
        let what = format!("`{}`", found.id.0);
        let created = commands[..found.at]
            .iter()
            .position(|c| matches!(c, Command::AddTrack(t) if t.id == current));
        let line = if let Some(j) = created {
            // La piste vient de la transaction : on la remonte (jamais une piste de l'utilisateur).
            let index = if h.role == Role::Group {
                let seq_j = found.before[j].active().ok_or("no active sequence")?;
                position(seq_j, &over_id).ok_or_else(|| {
                    format!(
                        "group {what} would be hidden under track `{}`: create its track with \
                         `index` above that track",
                        track_name(seq, h.over)
                    )
                })? as u32
            } else {
                0
            };
            if let Command::AddTrack(t) = &mut commands[j] {
                t.index = Some(index);
            }
            format!(
                "{what} was on new track `{}`, under video track `{}` where it would be hidden: \
                 the new track now goes above (a video track added without `index` goes BELOW the \
                 others).",
                track_name(seq, h.track),
                track_name(seq, h.over)
            )
        } else if let Some(free) = free_track(seq, lo, h.over, h.start, h.end) {
            let (id, name) = (free.id.clone(), free.name.clone());
            set_track(&mut commands[found.at], id);
            format!(
                "{what} was on track `{}`, under video track `{}` where it would be hidden: moved \
                 to track `{name}`, above.",
                track_name(seq, h.track),
                track_name(seq, h.over)
            )
        } else {
            let id = TrackId(format!("{}.up", found.id.0));
            let index = if h.role == Role::Group {
                h.over as u32
            } else {
                0
            };
            commands.insert(
                found.at,
                Command::AddTrack(AddTrack {
                    id: id.clone(),
                    kind: TrackKind::Video,
                    index: Some(index),
                    name: None,
                }),
            );
            set_track(&mut commands[found.at + 1], id);
            format!(
                "{what} was on track `{}`, under video track `{}` where it would be hidden: moved \
                 to a new video track {}.",
                track_name(seq, h.track),
                track_name(seq, h.over),
                if index == 0 {
                    "at the top"
                } else {
                    "just above it"
                }
            )
        };
        notes.push(line);
    }
    Err(
        "the transaction adds too many layers under videos: add one track at the top (`AddTrack` \
         with `index: 0`) and put the layers on it"
            .into(),
    )
}

/// Dernier contrôle sur l'état final : un clip ajouté plus tôt peut avoir été recouvert par une
/// vidéo posée ensuite dans la même transaction.
fn finish(
    project: &Project,
    commands: Vec<Command>,
    notes: Vec<String>,
) -> Result<(Vec<Command>, Vec<String>), String> {
    let tx = Transaction {
        label: String::new(),
        origin: Origin::Ai,
        commands: commands.clone(),
    };
    // Une transaction qui échoue sera refusée par la validation, avec son propre message.
    let Ok(applied) = apply_transaction(project, &tx) else {
        return Ok((commands, notes));
    };
    let Some(seq) = applied.project.active() else {
        return Ok((commands, notes));
    };
    for command in &commands {
        let Some((id, _)) = added(command) else {
            continue;
        };
        if let Some((index, clip)) = find(seq, id)
            && let Some(h) = hidden(&applied.project, seq, index, clip)
        {
            return Err(format!(
                "`{}` would be hidden: it is on track `{}`, under video track `{}`, which a clip of \
                 this transaction fills at the same time. Put `{}` on a video track above (a new \
                 one: `AddTrack` with `index: 0`).",
                id.0,
                track_name(seq, h.track),
                track_name(seq, h.over),
                id.0
            ));
        }
    }
    Ok((commands, notes))
}

/// Clips graphiques de `after` cachés sous une vidéo et absents de `before` : une ligne chacun
/// (autocritique).
pub fn hidden_lines(before: &Project, after: &Project) -> Vec<String> {
    let (Some(old), Some(seq)) = (before.active(), after.active()) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for (index, track) in seq.tracks.iter().enumerate() {
        for clip in track.clips.iter() {
            if find(old, &clip.id).is_some() {
                continue;
            }
            if let Some(h) = hidden(after, seq, index, clip) {
                lines.push(format!(
                    "- `{}` is on track `{}`, under video track `{}`: it is hidden. Put it on a \
                     video track above.",
                    clip.id.0,
                    track_name(seq, h.track),
                    track_name(seq, h.over)
                ));
            }
        }
    }
    lines
}
