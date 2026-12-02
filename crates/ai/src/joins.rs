//! Raccords son des montages construits par Rust (`assemble`, `cut_list`), banc 0.8.3 : le juge
//! entendait des « coupures audio abruptes » entre deux passages et à la fin d'un extrait. Chaque
//! raccord de son (deux clips bout à bout qui ne se suivent pas dans le média), et chaque bord
//! d'extrait pris au milieu du média, reçoit un micro-fondu de quelques images, comme un monteur,
//! en plus des 3 ms anti-clic de la séquence.

use editor_core::Flicks;
use editor_core::model::{Project, TrackKind};
use serde_json::{Value, json};

/// Les `SetClipFade` qui adoucissent les raccords de son de la séquence active de `project` :
/// fondu de sortie à gauche, d'entrée à droite, de `frames` images ; aussi le début d'un premier
/// clip et la fin d'un dernier clip pris au milieu de leur média. Jamais sur un fondu déjà posé
/// ni sur un clip trop court (moins de quatre fois le fondu).
pub fn fades(project: &Project, frames: i64) -> Vec<Value> {
    let Some(sequence) = project.active() else {
        return Vec::new();
    };
    let length = Flicks::from_frame(frames, sequence.fps);
    let media_end = |clip: &editor_core::model::Clip| {
        clip.media()
            .and_then(|m| project.asset(m))
            .and_then(|a| a.info.as_ref())
            .map_or(Flicks(i64::MAX), |i| i.duration)
    };
    let mut outs = Vec::new();
    let mut ins = Vec::new();
    for track in sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
    {
        let mut clips: Vec<_> = track.clips.iter().collect();
        clips.sort_by_key(|c| c.timeline_start);
        let long = |c: &editor_core::model::Clip| c.duration.0 >= length.0 * 4;
        for (n, clip) in clips.iter().enumerate() {
            let (from, to) = clip.material_range();
            let previous = n.checked_sub(1).map(|p| clips[p]);
            let next = clips.get(n + 1);
            // Le son qui précède ou suit sans couture : même média, instant suivant, bout à bout.
            let joined_before = previous.is_some_and(|p| {
                p.end() == clip.timeline_start
                    && p.media() == clip.media()
                    && p.material_range().1 == from
            });
            let joined_after = next.is_some_and(|q| {
                clip.end() == q.timeline_start
                    && q.media() == clip.media()
                    && q.material_range().0 == to
            });
            // Un bord qui coupe le son : raccord avec un autre passage, ou bord d'extrait.
            let cut_before = previous.map_or(from > Flicks::ZERO, |p| {
                p.end() == clip.timeline_start || from > Flicks::ZERO
            });
            let cut_after = next.map_or(to < media_end(clip), |q| {
                clip.end() == q.timeline_start || to < media_end(clip)
            });
            if !joined_before && cut_before && clip.props.fade_in.is_none() && long(clip) {
                ins.push(clip.id.0.clone());
            }
            if !joined_after && cut_after && clip.props.fade_out.is_none() && long(clip) {
                outs.push(clip.id.0.clone());
            }
        }
    }
    let mut commands = Vec::new();
    if !outs.is_empty() {
        commands.push(json!({"type": "SetClipFade", "clips": outs,
            "fade_out": {"duration": length.0}}));
    }
    if !ins.is_empty() {
        commands.push(json!({"type": "SetClipFade", "clips": ins,
            "fade_in": {"duration": length.0}}));
    }
    commands
}
