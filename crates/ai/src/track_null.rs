//! Zone suivie → objet nul animé (2026-11-30) : le résultat du suivi (`track.rs`) devient un nul
//! posé au-dessus du clip, dont la position et l'échelle suivent la zone à l'écran. On y lie
//! ensuite ce qu'on veut : un calque par la parenté (`SetParent`), un masque par `SetMaskParent`
//! (flou qui suit une plaque, cercle autour d'un produit, texte qui suit une voiture).
//!
//! Même calcul pour Bob et le MCP (`apply_preset` `track`) et le geste « Suivre une zone » de
//! l'app (IPC `plan_track`).
//!
//! Repères : la zone donnée par Bob ou l'app est en fractions du CADRE de la séquence (ce qu'on
//! voit : `look_sequence`, le viewer), convertie en fractions de l'image du média par le
//! placement du clip à cet instant (média ajusté au cadre, position, échelle, étirement,
//! rotation, ancre, parents). Le nul est en pixels de séquence depuis le centre du cadre, comme
//! toute position. Limites : les comportements et les effets de mouvement du clip ne sont pas
//! comptés ; la rotation de la zone n'est pas suivie.
//!
//! Keyframes : une par image analysée (`track::RATE`), lissées, puis seulement celles qui
//! changent le chemin de plus d'un pixel (ou d'un demi-pour-cent d'échelle), linéaires : ni
//! ressort ni rebond.

use crate::track::{End, Region, Request, Track, TrackPoint, smoothed};
use editor_core::Flicks;
use editor_core::model::{Clip, Project, Sequence, Vec2};
use editor_core::parenting::{ParentFrame, chain_at};
use serde_json::{Value, json};

/// Nom de la piste du nul (donnée du projet, comme les pistes du kit de marque).
pub const TRACK_NAME: &str = "Suivi";
/// Lissage : moyenne sur ±2 images analysées (0,4 s).
const SMOOTH: usize = 2;
/// Écart toléré au chemin quand on retire des keyframes : pixels de séquence, échelle.
const POSITION_TOLERANCE: f64 = 1.0;
const SCALE_TOLERANCE: f64 = 0.005;

/// Le placement d'un clip à un instant : de l'image du média (en fractions) aux pixels de
/// séquence depuis le centre du cadre, et retour.
#[derive(Debug, Clone, Copy)]
struct Placement {
    /// Taille de l'image du média, en pixels de la source.
    media: (f64, f64),
    /// Ajustement au cadre.
    fit: f64,
    position: (f64, f64),
    anchor: (f64, f64),
    /// Échelle × étirement, ajustement compris.
    k: (f64, f64),
    rotation: f64,
    parent: ParentFrame,
}

impl Placement {
    fn of(project: &Project, sequence: &Sequence, clip: &Clip, local: Flicks) -> Option<Placement> {
        let info = clip
            .media()
            .and_then(|m| project.asset(m))
            .and_then(|a| a.info.as_ref())
            .filter(|i| i.width > 0 && i.height > 0)?;
        let (w, h) = (info.width as f64, info.height as f64);
        let fit = (sequence.width as f64 / w).min(sequence.height as f64 / h);
        let t = &clip.props.transform;
        let position = t.position.value_at(local);
        let scale = f64::from(t.scale.value_at(local));
        let stretch = t.scale_xy.value_at(local);
        let k = (
            fit * scale * f64::from(stretch.x),
            fit * scale * f64::from(stretch.y),
        );
        if k.0.abs() < 1e-6 || k.1.abs() < 1e-6 {
            return None;
        }
        Some(Placement {
            media: (w, h),
            fit,
            position: (f64::from(position.x), f64::from(position.y)),
            anchor: (f64::from(t.anchor.x), f64::from(t.anchor.y)),
            k,
            rotation: f64::from(t.rotation.value_at(local)).to_radians(),
            parent: chain_at(sequence, clip, clip.timeline_start + local),
        })
    }

    /// Point de l'image du média (fractions) → pixels de séquence : `position + fit·ancre +
    /// R·K·(l − ancre)` (formule de `render/layout.rs`), puis les parents.
    fn on_screen(self, fx: f64, fy: f64) -> (f64, f64) {
        let l = ((fx - 0.5) * self.media.0, (fy - 0.5) * self.media.1);
        let d = (
            self.k.0 * (l.0 - self.anchor.0),
            self.k.1 * (l.1 - self.anchor.1),
        );
        let (sin, cos) = self.rotation.sin_cos();
        let own = Vec2 {
            x: (self.position.0 + self.fit * self.anchor.0 + cos * d.0 - sin * d.1) as f32,
            y: (self.position.1 + self.fit * self.anchor.1 + sin * d.0 + cos * d.1) as f32,
        };
        let p = self.parent.apply(own);
        (f64::from(p.x), f64::from(p.y))
    }

    /// L'inverse de `on_screen`.
    fn in_media(self, x: f64, y: f64) -> Option<(f64, f64)> {
        let own = self.parent.inverse()?.apply(Vec2 {
            x: x as f32,
            y: y as f32,
        });
        let r = (
            f64::from(own.x) - self.position.0 - self.fit * self.anchor.0,
            f64::from(own.y) - self.position.1 - self.fit * self.anchor.1,
        );
        let (sin, cos) = self.rotation.sin_cos();
        let d = (cos * r.0 + sin * r.1, -sin * r.0 + cos * r.1);
        let l = (
            self.anchor.0 + d.0 / self.k.0,
            self.anchor.1 + d.1 / self.k.1,
        );
        Some((l.0 / self.media.0 + 0.5, l.1 / self.media.1 + 0.5))
    }

    /// Largeur à l'écran d'une fraction `w` de la largeur du média, en pixels de séquence.
    fn width_on_screen(self, w: f64) -> f64 {
        (w * self.media.0 * self.k.0 * f64::from(self.parent.scale)).abs()
    }
}

/// Ce que demande Bob ou l'app : le clip, l'instant de la séquence, la zone en fractions du
/// cadre de la séquence (centre et taille).
pub fn request(
    project: &Project,
    sequence: &Sequence,
    clip: &Clip,
    at: Flicks,
    region: Region,
) -> Result<Request, String> {
    let id = &clip.id.0;
    if at < clip.timeline_start || at >= clip.timeline_start + clip.duration {
        return Err(format!("the instant is outside clip `{id}`"));
    }
    let local = at - clip.timeline_start;
    let place = Placement::of(project, sequence, clip, local)
        .ok_or_else(|| format!("clip `{id}` shows no picture: only a video can be tracked"))?;
    let (sw, sh) = (sequence.width as f64, sequence.height as f64);
    let (cx, cy) = place
        .in_media((region.x - 0.5) * sw, (region.y - 0.5) * sh)
        .ok_or("the clip has a scale of 0 at this instant")?;
    // Pixels de séquence par pixel du média, sur chaque axe (rotation de la zone ignorée).
    let parent = f64::from(place.parent.scale).abs();
    let w = region.w * sw / (place.media.0 * place.k.0.abs() * parent);
    let h = region.h * sh / (place.media.1 * place.k.1.abs() * parent);
    let (from, to) = clip.material_range();
    Ok(Request {
        at: clip.source_time_at(local).0,
        region: Region { x: cx, y: cy, w, h },
        from: from.0,
        to: (to - Flicks(1)).max(from).0,
    })
}

/// L'inverse de `request` pour une zone de l'IMAGE DU MÉDIA (fractions, centre et taille) :
/// où elle est à l'écran à l'instant `at` de la séquence. Rend `[x, y, largeur, hauteur]`, centre
/// en pixels de séquence depuis le centre du cadre (effets sur la sélection : un visage détecté).
pub fn region_on_screen(
    project: &Project,
    sequence: &Sequence,
    clip: &Clip,
    at: Flicks,
    region: Region,
) -> Option<[f64; 4]> {
    let local = at - clip.timeline_start;
    let place = Placement::of(project, sequence, clip, local)?;
    let (x, y) = place.on_screen(region.x, region.y);
    let parent = f64::from(place.parent.scale).abs();
    let w = place.width_on_screen(region.w);
    let h = (region.h * place.media.1 * place.k.1 * parent).abs();
    Some([x, y, w, h])
}

/// Ce que le suivi a donné, pour Bob et l'UI.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// Id du nul créé.
    pub null: String,
    /// Plage suivie, en temps de la séquence.
    pub start: Flicks,
    pub end: Flicks,
    pub before: End,
    pub after: End,
    pub keys: usize,
}

/// Les commandes qui posent le nul animé : une piste « Suivi » tout en haut, le nul sur la durée
/// suivie, ses keyframes de position et d'échelle (échelle 1 à l'instant donné).
pub fn build(
    project: &Project,
    sequence: &Sequence,
    clip: &Clip,
    track: &Track,
    at: Flicks,
    id_prefix: &str,
) -> Result<(Vec<Value>, Summary), String> {
    let id = &clip.id.0;
    let points = smoothed(&track.points, SMOOTH);
    // Chaque zone suivie, au temps du clip (un clip inversé lit le média à rebours).
    let mut seen: Vec<(Flicks, TrackPoint)> = points
        .iter()
        .enumerate()
        .map(|(n, p)| (clip.local_at_source(track.time_of(n)), *p))
        .filter(|(local, _)| *local >= Flicks::ZERO && *local < clip.duration)
        .collect();
    seen.sort_by_key(|(local, _)| *local);
    seen.dedup_by_key(|(local, _)| *local);
    if seen.len() < 2 {
        return Err(format!(
            "the region could not be followed in clip `{id}` (lost at once)"
        ));
    }
    // Position et largeur à l'écran de chaque zone.
    let mut samples: Vec<(Flicks, (f64, f64), f64)> = Vec::new();
    for (local, p) in &seen {
        let place = Placement::of(project, sequence, clip, *local)
            .ok_or_else(|| format!("clip `{id}` has a scale of 0"))?;
        let (x, y) = place.on_screen(f64::from(p.x), f64::from(p.y));
        samples.push((*local, (x, y), place.width_on_screen(f64::from(p.w))));
    }
    // Échelle 1 à l'instant donné : un calque lié à ce moment garde sa taille.
    let local_at = at - clip.timeline_start;
    let reference = samples
        .iter()
        .min_by_key(|(local, _, _)| (local.0 - local_at.0).abs())
        .map(|s| s.2)
        .filter(|w| *w > 1e-6)
        .ok_or("the tracked region has no width")?;
    let fps = sequence.fps;
    let first = samples[0].0;
    let last = samples[samples.len() - 1].0;
    // Le nul commence à l'image de la séquence où la zone apparaît, et finit à la suivante de
    // la dernière zone suivie.
    let null_at = Flicks::from_frame((clip.timeline_start + first).to_frame_floor(fps), fps);
    let null_end = Flicks::from_frame((clip.timeline_start + last).to_frame_floor(fps) + 1, fps)
        .min(clip.timeline_start + clip.duration);
    let duration = (null_end - null_at).max(Flicks::from_frame(1, fps));
    let keys: Vec<(Flicks, (f64, f64), f64)> = samples
        .iter()
        .map(|(local, p, w)| {
            let t = (clip.timeline_start + *local - null_at).clamp(Flicks::ZERO, duration);
            (t, *p, w / reference)
        })
        .collect();
    let kept = simplify(&keys);

    let track_id = format!("{id_prefix}-track");
    let null_id = format!("{id_prefix}-null");
    let mut commands = vec![
        json!({"type": "AddTrack", "id": track_id, "kind": "video", "index": 0,
            "name": TRACK_NAME}),
        json!({"type": "AddNull", "id": null_id, "track": track_id, "at": null_at.0,
            "duration": duration.0}),
    ];
    let vec2 = |(x, y): (f64, f64)| json!({"x": (x * 10.0).round() / 10.0, "y": (y * 10.0).round() / 10.0});
    let scale = |s: f64| (s * 10_000.0).round() / 10_000.0;
    for (t, p, s) in kept.iter().map(|&n| keys[n]) {
        commands.push(
            json!({"type": "SetKeyframe", "clip": null_id, "prop": "position",
            "time": t.0, "value": vec2(p), "easing": {"type": "linear"}}),
        );
        commands.push(
            json!({"type": "SetKeyframe", "clip": null_id, "prop": "scale",
            "time": t.0, "value": scale(s), "easing": {"type": "linear"}}),
        );
    }
    Ok((
        commands,
        Summary {
            null: null_id,
            start: null_at,
            end: null_at + duration,
            before: track.before,
            after: track.after,
            keys: kept.len(),
        },
    ))
}

/// Les keyframes à garder (rangs) : les deux bouts, puis, comme Ramer-Douglas-Peucker, la plus
/// éloignée de la droite entre deux gardées tant qu'elle s'en écarte de plus que la tolérance.
fn simplify(keys: &[(Flicks, (f64, f64), f64)]) -> Vec<usize> {
    let mut keep = vec![false; keys.len()];
    keep[0] = true;
    keep[keys.len() - 1] = true;
    let mut stack = vec![(0, keys.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (ta, pa, sa) = keys[a];
        let (tb, pb, sb) = keys[b];
        let span = (tb.0 - ta.0).max(1) as f64;
        let mut worst = (0.0, a);
        for (n, &(t, p, s)) in keys.iter().enumerate().take(b).skip(a + 1) {
            let u = (t.0 - ta.0) as f64 / span;
            let (x, y) = (pa.0 + (pb.0 - pa.0) * u, pa.1 + (pb.1 - pa.1) * u);
            let off = ((p.0 - x).hypot(p.1 - y) / POSITION_TOLERANCE)
                .max((s - (sa + (sb - sa) * u)).abs() / SCALE_TOLERANCE);
            if off > worst.0 {
                worst = (off, n);
            }
        }
        if worst.0 > 1.0 {
            keep[worst.1] = true;
            stack.push((a, worst.1));
            stack.push((worst.1, b));
        }
    }
    (0..keys.len()).filter(|n| keep[*n]).collect()
}

/// Une fin de suivi dite à Bob ou à l'utilisateur.
pub fn end_text(end: End) -> &'static str {
    match end {
        End::Edge => "clip edge reached",
        End::LeftFrame => "the region left the frame",
        End::Lost => "lost (hidden, blurred or changed too much)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un média 4K ajusté à 0,5 (séquence 1080p), placé en (40, -20).
    fn place(scale: f32, rotation: f32, anchor: Vec2) -> Placement {
        let fit = 0.5;
        let s = f64::from(scale);
        Placement {
            media: (3840.0, 2160.0),
            fit,
            position: (40.0, -20.0),
            anchor: (f64::from(anchor.x), f64::from(anchor.y)),
            k: (fit * s, fit * s),
            rotation: f64::from(rotation).to_radians(),
            parent: ParentFrame::IDENTITY,
        }
    }

    #[test]
    fn a_media_point_goes_to_the_screen_and_back() {
        let p = place(1.3, 15.0, Vec2 { x: 100.0, y: -50.0 });
        let (x, y) = p.on_screen(0.25, 0.7);
        let (fx, fy) = p.in_media(x, y).unwrap();
        assert!(
            (fx - 0.25).abs() < 1e-4 && (fy - 0.7).abs() < 1e-4,
            "{fx} {fy}"
        );
    }

    #[test]
    fn the_media_center_is_at_the_clip_position_without_anchor() {
        let p = place(2.0, 30.0, Vec2::ZERO);
        let (x, y) = p.on_screen(0.5, 0.5);
        assert!((x - 40.0).abs() < 1e-3 && (y + 20.0).abs() < 1e-3);
        // Un quart de largeur à droite du centre, échelle 2, ajusté à 0,5 : 960 px, tournés.
        let (x, y) = p.on_screen(0.75, 0.5);
        let r = 30f64.to_radians();
        assert!((x - (40.0 + 960.0 * r.cos())).abs() < 1e-2);
        assert!((y - (-20.0 + 960.0 * r.sin())).abs() < 1e-2);
    }

    #[test]
    fn simplifying_a_straight_move_keeps_only_its_ends() {
        let keys: Vec<(Flicks, (f64, f64), f64)> = (0..20)
            .map(|n| (Flicks(n * 100), (n as f64 * 7.0, 3.0), 1.0))
            .collect();
        assert_eq!(simplify(&keys), vec![0, 19]);
        // Un coude au milieu reste.
        let bent: Vec<(Flicks, (f64, f64), f64)> = (0..21)
            .map(|n| {
                let x = if n <= 10 { n as f64 * 5.0 } else { 50.0 };
                (Flicks(n * 100), (x, 0.0), 1.0)
            })
            .collect();
        assert_eq!(simplify(&bent), vec![0, 10, 20]);
    }
}
