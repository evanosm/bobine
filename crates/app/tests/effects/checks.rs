//! Contrôles GRATUITS du résultat d'un effet sur la sélection : lus sur le projet APRÈS la
//! proposition, sans réseau ni rendu. Ce sont des repères (la boîte d'un texte est estimée, pas
//! mesurée par le moteur de texte) : un échec dit « regarde cette vidéo », pas « c'est faux ».
//!
//! - `in_selection` : tout ce que l'effet crée tient dans l'étendue de la sélection ;
//! - `text_off_faces` : aucun texte ne recouvre un visage (visages de l'hôte, YuNet) ;
//! - `text_in_safe_zone` : aucun texte hors de la zone sûre (9:16 : les interfaces du réseau
//!   couvrent le haut, le bas et les bords) ;
//! - `text_readable` : taille minimale des lettres ;
//! - `subject_follows` : si un sujet est suivi, le nul reste près du visage visé.

use editor_ai::faces::Faces;
use editor_core::Flicks;
use editor_core::ids::ClipId;
use editor_core::model::{Clip, ClipSource, Project, Sequence, TrackKind};
use editor_core::parenting::find_clip;
use editor_core::time::FLICKS_PER_SECOND;
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// Tolérance sur les bords de la sélection (secondes) : une image ou deux, des fondus.
pub const EDGE_TOLERANCE_S: f64 = 0.1;
/// Part de la hauteur de la séquence en dessous de laquelle un texte est trop petit pour être lu.
pub const MIN_TEXT_HEIGHT: f64 = 0.028;
/// Part de la boîte d'un visage qu'un texte peut recouvrir avant que ce soit un défaut.
pub const MAX_FACE_OVERLAP: f64 = 0.15;
/// Écart toléré entre le nul suivi et le visage visé, en part de la hauteur de la séquence.
pub const TRACK_TOLERANCE: f64 = 0.10;
/// Zone sûre en 9:16 (parts de la largeur et de la hauteur) : bords, haut (nom du compte, onglets),
/// bas (légende, boutons). Sans format vertical : 5 % de marge partout.
const SAFE_VERTICAL: Margins = Margins {
    left: 0.06,
    right: 0.06,
    top: 0.08,
    bottom: 0.20,
};
const SAFE_HORIZONTAL: Margins = Margins {
    left: 0.05,
    right: 0.05,
    top: 0.05,
    bottom: 0.05,
};
/// Instants regardés dans la vie d'un calque (parts de sa durée) : l'entrée et la sortie animées
/// sont laissées de côté.
const SAMPLES: [f64; 3] = [0.35, 0.5, 0.65];
/// Largeur d'un caractère moyen, en part du corps (Montserrat gras, mesuré à l'oeil).
const CHAR_WIDTH: f64 = 0.6;

struct Margins {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

/// Le visage que l'effet doit suivre, d'après la demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Aucun suivi attendu.
    #[default]
    None,
    /// Le visage le plus à gauche du cadre.
    Left,
    /// Le visage le plus à droite.
    Right,
    /// Celui qui parle (bouche la plus mobile).
    Speaker,
    /// Le plus grand visage (une seule personne : l'hôte, le joueur).
    Any,
}

/// Ce qu'un contrôle a dit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

impl Check {
    fn new(name: &'static str, problems: Vec<String>, ok_detail: String) -> Check {
        Check {
            name,
            ok: problems.is_empty(),
            detail: if problems.is_empty() {
                ok_detail
            } else {
                problems.join(" ; ")
            },
        }
    }
}

/// Tout ce qu'il faut pour contrôler un résultat.
pub struct Setup<'a> {
    pub before: &'a Project,
    pub after: &'a Project,
    /// Ids des clips sélectionnés.
    pub selected: &'a [String],
    /// Les visages d'un média (id du média).
    pub faces: &'a dyn Fn(&str) -> Option<Rc<Faces>>,
    pub vertical: bool,
    pub target: Target,
}

/// Un rectangle centré, en pixels de la séquence autour de son centre (+y vers le bas).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn overlap_area(&self, other: &Rect) -> f64 {
        let dx = (self.cx + self.w / 2.0).min(other.cx + other.w / 2.0)
            - (self.cx - self.w / 2.0).max(other.cx - other.w / 2.0);
        let dy = (self.cy + self.h / 2.0).min(other.cy + other.h / 2.0)
            - (self.cy - self.h / 2.0).max(other.cy - other.h / 2.0);
        dx.max(0.0) * dy.max(0.0)
    }
}

/// Un visage dans le cadre de la séquence.
#[derive(Debug, Clone, Copy)]
struct FaceBox {
    rect: Rect,
    talk: f64,
}

fn secs(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

fn at_fraction(clip: &Clip, fraction: f64) -> Flicks {
    clip.timeline_start + Flicks((clip.duration.0 as f64 * fraction) as i64)
}

/// Position (centre, pixels) et échelle d'un clip à l'instant `at` de la timeline, parents compris
/// (un nul suivi, un groupe) : leurs positions s'ajoutent, mises à l'échelle du parent. La mise
/// en page automatique des groupes n'est pas rejouée : un texte dans un groupe est placé autour
/// de la position du groupe.
fn world(sequence: &Sequence, clip: &Clip, at: Flicks, depth: usize) -> (f64, f64, f64) {
    let local = (at - clip.timeline_start)
        .max(Flicks::ZERO)
        .min(clip.duration);
    let t = &clip.props.transform;
    let p = t.position.value_at(local);
    let s = f64::from(t.scale.value_at(local));
    let parent = clip
        .props
        .parent
        .as_ref()
        .and_then(|id| find_clip(sequence, id))
        .filter(|_| depth < 8);
    match parent {
        Some(parent) => {
            let (px, py, ps) = world(sequence, parent, at, depth + 1);
            (px + f64::from(p.x) * ps, py + f64::from(p.y) * ps, s * ps)
        }
        None => (f64::from(p.x), f64::from(p.y), s),
    }
}

/// La boîte estimée d'un clip texte à l'instant `at` : lignes, largeur de la plus longue, corps,
/// échelle, marge du fond.
fn text_rect(sequence: &Sequence, clip: &Clip, at: Flicks) -> Option<Rect> {
    let ClipSource::Text(source) = &clip.source else {
        return None;
    };
    let style = &source.style;
    let (cx, cy, scale) = world(sequence, clip, at, 0);
    let size = f64::from(style.font_size);
    let widest = source
        .text
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let mut width = widest * size * CHAR_WIDTH * if style.uppercase { 1.1 } else { 1.0 };
    let mut lines = source.text.lines().count().max(1) as f64;
    let wrap = f64::from(style.max_width);
    if wrap > 0.0 && width > wrap {
        lines *= (width / wrap).ceil();
        width = wrap;
    }
    let pad = if style.background.enabled {
        f64::from(style.background.padding)
    } else {
        0.0
    };
    Some(Rect {
        cx,
        cy,
        w: (width + 2.0 * pad) * scale,
        h: (lines * size * f64::from(style.line_height) + 2.0 * pad) * scale,
    })
}

/// Les visages visibles à l'instant `at` : sur le clip vidéo sélectionné qui montre ce temps,
/// replacés dans le cadre de la séquence (l'échelle d'un clip est relative aux pixels du média : 1 = taille native, puis la
/// position du clip).
fn faces_at(setup: &Setup, sequence: &Sequence, at: Flicks) -> Vec<FaceBox> {
    let clip = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .find(|c| {
            setup.selected.contains(&c.id.0)
                && c.media().is_some()
                && c.timeline_start <= at
                && at < c.end()
        });
    let Some(clip) = clip else {
        return Vec::new();
    };
    let media = clip.media().map(|m| m.0.clone()).unwrap_or_default();
    let info = setup
        .after
        .asset(&editor_core::ids::MediaId(media.clone()))
        .and_then(|a| a.info.as_ref());
    let (Some(info), Some(faces)) = (info, (setup.faces)(&media)) else {
        return Vec::new();
    };
    if info.width == 0 || info.height == 0 || faces.rate <= 0.0 {
        return Vec::new();
    }
    let local = at - clip.timeline_start;
    let media_time = clip.source_time_at(local);
    let index = ((media_time.0 - faces.start) as f64 / FLICKS_PER_SECOND as f64 * faces.rate)
        .round()
        .max(0.0) as usize;
    let Some(frame) = faces.frames.get(index) else {
        return Vec::new();
    };
    // Même conversion média → écran que le rendu (ajustement au cadre de la séquence compris :
    // en 9:16 « fit », une image 1920 px est montrée sur 1080).
    frame
        .iter()
        .filter(|f| f.score >= 0.5)
        .filter_map(|f| {
            let region = editor_ai::track::Region {
                x: f64::from(f.x),
                y: f64::from(f.y),
                w: f64::from(f.w),
                h: f64::from(f.h),
            };
            let [cx, cy, w, h] =
                editor_ai::track_null::region_on_screen(setup.after, sequence, clip, at, region)?;
            Some(FaceBox {
                rect: Rect { cx, cy, w, h },
                talk: f64::from(f.talk),
            })
        })
        .collect()
}

/// Le visage visé parmi ceux de l'image.
fn target_face(target: Target, faces: &[FaceBox]) -> Option<FaceBox> {
    let by = |key: &dyn Fn(&FaceBox) -> f64| {
        faces
            .iter()
            .copied()
            .max_by(|a, b| key(a).total_cmp(&key(b)))
    };
    match target {
        Target::None => None,
        Target::Left => by(&|f| -f.rect.cx),
        Target::Right => by(&|f| f.rect.cx),
        Target::Speaker => by(&|f| f.talk),
        Target::Any => by(&|f| f.rect.w * f.rect.h),
    }
}

/// Les clips que la proposition crée (ids absents de la séquence d'avant).
fn created<'a>(setup: &Setup, sequence: &'a Sequence) -> Vec<&'a Clip> {
    let known: Vec<&ClipId> = setup
        .before
        .active()
        .map(|s| {
            s.tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(|c| &c.id))
                .collect()
        })
        .unwrap_or_default();
    sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| !known.contains(&&c.id))
        .collect()
}

/// L'étendue de la sélection sur la timeline.
fn selection_span(setup: &Setup, sequence: &Sequence) -> Option<(Flicks, Flicks)> {
    let clips: Vec<&Clip> = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| setup.selected.contains(&c.id.0))
        .collect();
    let start = clips.iter().map(|c| c.timeline_start).min()?;
    let end = clips.iter().map(|c| c.end()).max()?;
    Some((start, end))
}

/// Lance tous les contrôles.
pub fn run(setup: &Setup) -> Vec<Check> {
    let Some(sequence) = setup.after.active() else {
        return vec![Check {
            name: "in_selection",
            ok: false,
            detail: "aucune séquence active".into(),
        }];
    };
    let made = created(setup, sequence);
    let mut checks = vec![in_selection(setup, sequence, &made)];
    let texts: Vec<&Clip> = made
        .iter()
        .copied()
        .filter(|c| matches!(c.source, ClipSource::Text(_)))
        .collect();
    checks.push(text_off_faces(setup, sequence, &texts));
    checks.push(text_in_safe_zone(setup, sequence, &texts));
    checks.push(text_readable(sequence, &texts));
    if setup.target != Target::None {
        checks.push(subject_follows(setup, sequence, &made));
    }
    checks
}

fn in_selection(setup: &Setup, sequence: &Sequence, made: &[&Clip]) -> Check {
    let Some((start, end)) = selection_span(setup, sequence) else {
        return Check {
            name: "in_selection",
            ok: false,
            detail: "la sélection n'existe plus dans la séquence".into(),
        };
    };
    let tolerance = EDGE_TOLERANCE_S;
    let problems: Vec<String> = made
        .iter()
        .filter(|c| {
            secs(start) - secs(c.timeline_start) > tolerance
                || secs(c.end()) - secs(end) > tolerance
        })
        .map(|c| {
            format!(
                "{} {:.1}-{:.1} s hors de {:.1}-{:.1} s",
                c.id.0,
                secs(c.timeline_start),
                secs(c.end()),
                secs(start),
                secs(end)
            )
        })
        .collect();
    Check::new(
        "in_selection",
        problems,
        format!(
            "{} calque(s) créé(s), tous dans {:.1}-{:.1} s",
            made.len(),
            secs(start),
            secs(end)
        ),
    )
}

fn text_off_faces(setup: &Setup, sequence: &Sequence, texts: &[&Clip]) -> Check {
    let mut problems = Vec::new();
    let mut seen_faces = false;
    for clip in texts {
        for fraction in SAMPLES {
            let at = at_fraction(clip, fraction);
            let Some(text) = text_rect(sequence, clip, at) else {
                continue;
            };
            for face in faces_at(setup, sequence, at) {
                seen_faces = true;
                let share = text.overlap_area(&face.rect) / (face.rect.w * face.rect.h).max(1.0);
                if share > MAX_FACE_OVERLAP {
                    problems.push(format!(
                        "{} recouvre {:.0} % d'un visage à {:.1} s",
                        clip.id.0,
                        share * 100.0,
                        secs(at)
                    ));
                    break;
                }
            }
        }
    }
    problems.dedup();
    Check::new(
        "text_off_faces",
        problems,
        match (texts.len(), seen_faces) {
            (0, _) => "aucun texte créé".into(),
            (n, true) => format!("{n} texte(s), aucun sur un visage"),
            (n, false) => format!("{n} texte(s), aucun visage mesuré sur la sélection"),
        },
    )
}

fn text_in_safe_zone(setup: &Setup, sequence: &Sequence, texts: &[&Clip]) -> Check {
    let m = if setup.vertical {
        &SAFE_VERTICAL
    } else {
        &SAFE_HORIZONTAL
    };
    let (w, h) = (f64::from(sequence.width), f64::from(sequence.height));
    let (left, right) = (-w / 2.0 + m.left * w, w / 2.0 - m.right * w);
    let (top, bottom) = (-h / 2.0 + m.top * h, h / 2.0 - m.bottom * h);
    let mut problems = Vec::new();
    for clip in texts {
        for fraction in SAMPLES {
            let at = at_fraction(clip, fraction);
            let Some(r) = text_rect(sequence, clip, at) else {
                continue;
            };
            let outside = r.cx - r.w / 2.0 < left - 1.0
                || r.cx + r.w / 2.0 > right + 1.0
                || r.cy - r.h / 2.0 < top - 1.0
                || r.cy + r.h / 2.0 > bottom + 1.0;
            if outside {
                problems.push(format!(
                    "{} sort de la zone sûre à {:.1} s (centre {:.0}, {:.0} ; boîte {:.0} × {:.0} px)",
                    clip.id.0,
                    secs(at),
                    r.cx,
                    r.cy,
                    r.w,
                    r.h
                ));
                break;
            }
        }
    }
    Check::new(
        "text_in_safe_zone",
        problems,
        format!(
            "{} texte(s) dans la zone sûre {}",
            texts.len(),
            if setup.vertical { "9:16" } else { "16:9" }
        ),
    )
}

fn text_readable(sequence: &Sequence, texts: &[&Clip]) -> Check {
    let minimum = MIN_TEXT_HEIGHT * f64::from(sequence.height);
    let mut problems = Vec::new();
    for clip in texts {
        let ClipSource::Text(source) = &clip.source else {
            continue;
        };
        let at = at_fraction(clip, 0.5);
        let (_, _, scale) = world(sequence, clip, at, 0);
        let size = f64::from(source.style.font_size) * scale;
        if size < minimum {
            problems.push(format!(
                "{} : corps {size:.0} px sous le minimum {minimum:.0} px",
                clip.id.0
            ));
        }
    }
    Check::new(
        "text_readable",
        problems,
        format!(
            "{} texte(s) au corps d'au moins {minimum:.0} px",
            texts.len()
        ),
    )
}

fn subject_follows(setup: &Setup, sequence: &Sequence, made: &[&Clip]) -> Check {
    let nulls: Vec<&&Clip> = made
        .iter()
        .filter(|c| matches!(c.source, ClipSource::Null))
        .collect();
    if nulls.is_empty() {
        return Check {
            name: "subject_follows",
            ok: false,
            detail: "aucun nul de suivi créé (l'effet est resté fixe ?)".into(),
        };
    }
    let mut gaps = Vec::new();
    for null in &nulls {
        for fraction in [0.1, 0.3, 0.5, 0.7, 0.9] {
            let at = at_fraction(null, fraction);
            let Some(face) = target_face(setup.target, &faces_at(setup, sequence, at)) else {
                continue;
            };
            let (x, y, _) = world(sequence, null, at, 0);
            let gap = ((x - face.rect.cx).powi(2) + (y - face.rect.cy).powi(2)).sqrt()
                / f64::from(sequence.height);
            gaps.push(gap);
        }
    }
    if gaps.is_empty() {
        return Check {
            name: "subject_follows",
            ok: false,
            detail: "aucun visage mesuré là où le nul passe".into(),
        };
    }
    gaps.sort_by(f64::total_cmp);
    let median = gaps[gaps.len() / 2];
    Check {
        name: "subject_follows",
        ok: median <= TRACK_TOLERANCE,
        detail: format!(
            "écart médian {:.1} % de la hauteur entre le nul et le visage visé (tolérance {:.0} %)",
            median * 100.0,
            TRACK_TOLERANCE * 100.0
        ),
    }
}

/// « Autre version » doit donner un autre gabarit que la première proposition.
pub fn variant_differs(first_template: &str, other_template: &str) -> Check {
    Check {
        name: "variant_differs",
        ok: first_template != other_template,
        detail: format!("première : {first_template} ; autre version : {other_template}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_ai::faces::{self, Face};
    use editor_core::command::Command;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Origin, Transaction, apply_transaction};
    use serde_json::{Value, json};

    const SECOND: i64 = FLICKS_PER_SECOND;

    fn apply(project: &Project, commands: Vec<Value>) -> Project {
        let tx = Transaction {
            label: "test".into(),
            origin: Origin::User,
            commands: commands
                .into_iter()
                .map(|c| serde_json::from_value::<Command>(c).unwrap())
                .collect(),
        };
        apply_transaction(project, &tx).unwrap().project
    }

    /// Séquence 1080 × 1920 (9:16), un rush 1080 × 1920 de 20 s sur V1 (c0) : échelle 1, le média
    /// remplit le cadre.
    fn start() -> Project {
        let empty = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        apply(
            &empty,
            vec![
                json!({"type": "SetSequenceSettings", "width": 1080, "height": 1920,
                    "fps": {"num": 30, "den": 1}, "auto_settings": false}),
                json!({"type": "ImportMedia", "assets": [{"id": "rush", "path": "/rush.mp4",
                    "fingerprint": "rush"}]}),
                json!({"type": "SetMediaInfo", "media": "rush", "info": {"kind": "video",
                    "duration": 20 * SECOND, "width": 1080, "height": 1920,
                    "fps": {"num": 30, "den": 1}, "audio_streams": 1}}),
                json!({"type": "AddClip", "id": "c0", "media": "rush", "track": "s.v1", "at": 0,
                    "duration": 10 * SECOND}),
            ],
        )
    }

    /// Deux visages : un à gauche (x 0,3), un à droite (x 0,7) qui parle, au milieu du cadre.
    fn faces_of(_media: &str) -> Option<Rc<Faces>> {
        let face = |x: f32, talk: f32| Face {
            x,
            y: 0.5,
            w: 0.12,
            h: 0.1,
            eyes: 0.45,
            mouth: [x - 0.02, 0.55, x + 0.02, 0.55],
            score: 0.9,
            talk,
        };
        Some(Rc::new(Faces {
            version: faces::VERSION,
            rate: 5.0,
            start: 0,
            frames: (0..100)
                .map(|_| vec![face(0.3, 0.01), face(0.7, 0.08)])
                .collect(),
        }))
    }

    fn setup<'a>(before: &'a Project, after: &'a Project, target: Target) -> Setup<'a> {
        static SELECTED: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        Setup {
            before,
            after,
            selected: SELECTED.get_or_init(|| vec!["c0".to_string()]),
            faces: &faces_of,
            vertical: true,
            target,
        }
    }

    fn text(after: Vec<Value>, project: &Project) -> Project {
        let mut commands = vec![
            json!({"type": "AddTrack", "id": "t1", "kind": "video", "index": 0, "name": "Texte"}),
        ];
        commands.extend(after);
        apply(project, commands)
    }

    fn add_text(id: &str, text: &str, size: f64, x: f64, y: f64, at: i64, dur: i64) -> Value {
        json!({"type": "AddTextClip", "id": id, "track": "t1", "at": at * SECOND,
            "duration": dur * SECOND, "text": text, "style": {"font_size": size},
            "position": {"x": x, "y": y}})
    }

    fn check<'a>(checks: &'a [Check], name: &str) -> &'a Check {
        checks.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn a_title_in_the_safe_zone_away_from_faces_passes_every_check() {
        let before = start();
        // Le visage de gauche est à (0,3 - 0,5) × 1080 = -216 px, au centre en hauteur.
        let after = text(
            vec![add_text(
                "ai-1",
                "Trente assureurs",
                90.0,
                0.0,
                -600.0,
                1,
                5,
            )],
            &before,
        );
        let checks = run(&setup(&before, &after, Target::None));
        assert!(checks.iter().all(|c| c.ok), "{checks:?}");
        assert!(
            checks.len() == 4,
            "pas de contrôle de suivi sans sujet : {checks:?}"
        );
    }

    #[test]
    fn a_text_on_a_face_is_reported() {
        let before = start();
        // Centré sur le visage de gauche : (-216, 0).
        let after = text(
            vec![add_text("ai-1", "Rose", 90.0, -216.0, 0.0, 1, 5)],
            &before,
        );
        let checks = run(&setup(&before, &after, Target::None));
        let faces = check(&checks, "text_off_faces");
        assert!(!faces.ok && faces.detail.contains("ai-1"), "{faces:?}");
    }

    #[test]
    fn a_text_under_the_chin_of_a_face_is_accepted() {
        let before = start();
        // Les visages tiennent dans ±96 px autour de y = 0 : un texte à 170 px dessous ne les touche pas.
        let after = text(
            vec![add_text("ai-1", "Rose", 60.0, -216.0, 170.0, 1, 5)],
            &before,
        );
        assert!(
            check(
                &run(&setup(&before, &after, Target::None)),
                "text_off_faces"
            )
            .ok
        );
    }

    #[test]
    fn a_text_in_the_bottom_band_or_over_the_edge_leaves_the_vertical_safe_zone() {
        let before = start();
        let low = text(
            vec![add_text("ai-1", "Abonne-toi", 80.0, 0.0, 800.0, 1, 5)],
            &before,
        );
        let wide = text(
            vec![add_text(
                "ai-2",
                "Un titre beaucoup trop long pour tenir",
                90.0,
                0.0,
                -600.0,
                1,
                5,
            )],
            &before,
        );
        for after in [&low, &wide] {
            let zone = run(&setup(&before, after, Target::None));
            assert!(!check(&zone, "text_in_safe_zone").ok, "{zone:?}");
        }
        let zone = run(&setup(&before, &low, Target::None));
        assert!(check(&zone, "text_in_safe_zone").detail.contains("ai-1"));
    }

    #[test]
    fn a_tiny_text_is_not_readable() {
        let before = start();
        let after = text(
            vec![add_text("ai-1", "Petit", 30.0, 0.0, -600.0, 1, 5)],
            &before,
        );
        let checks = run(&setup(&before, &after, Target::None));
        assert!(!check(&checks, "text_readable").ok);
        let big = text(
            vec![add_text("ai-1", "Grand", 90.0, 0.0, -600.0, 1, 5)],
            &before,
        );
        assert!(check(&run(&setup(&before, &big, Target::None)), "text_readable").ok);
    }

    #[test]
    fn a_layer_that_outlives_the_selection_is_reported() {
        let before = start();
        // La sélection dure 10 s ; le texte va jusqu'à 14 s.
        let after = text(
            vec![add_text("ai-1", "Trop long", 90.0, 0.0, -600.0, 8, 6)],
            &before,
        );
        let checks = run(&setup(&before, &after, Target::None));
        let selection = check(&checks, "in_selection");
        assert!(
            !selection.ok && selection.detail.contains("ai-1"),
            "{selection:?}"
        );
    }

    /// Un nul créé sur la sélection, immobile à `(x, y)` (deux images clés).
    fn with_null(project: &Project, x: f64, y: f64) -> Project {
        apply(
            project,
            vec![
                json!({"type": "AddTrack", "id": "t2", "kind": "video", "index": 0, "name": "Suivi"}),
                json!({"type": "AddNull", "id": "ai-null", "track": "t2", "at": 0,
                    "duration": 10 * SECOND}),
                json!({"type": "SetKeyframe", "clip": "ai-null", "prop": "position", "time": 0,
                    "value": {"x": x, "y": y}, "easing": {"type": "linear"}}),
                json!({"type": "SetKeyframe", "clip": "ai-null", "prop": "position",
                    "time": 9 * SECOND, "value": {"x": x, "y": y}, "easing": {"type": "linear"}}),
            ],
        )
    }

    #[test]
    fn a_null_on_the_left_face_follows_it_but_not_the_right_one() {
        let before = start();
        let on_left = with_null(&before, -216.0, 0.0);
        let left = run(&setup(&before, &on_left, Target::Left));
        assert!(check(&left, "subject_follows").ok, "{left:?}");
        // Le visage visé est celui qui parle (à droite) : le nul de gauche en est loin.
        let speaker = run(&setup(&before, &on_left, Target::Speaker));
        assert!(!check(&speaker, "subject_follows").ok, "{speaker:?}");
    }

    #[test]
    fn a_tracked_effect_without_any_null_fails_the_follow_check() {
        let before = start();
        let after = text(
            vec![add_text("ai-1", "Rose", 60.0, -216.0, 170.0, 1, 5)],
            &before,
        );
        let checks = run(&setup(&before, &after, Target::Left));
        assert!(!check(&checks, "subject_follows").ok);
    }

    #[test]
    fn a_text_bound_to_a_null_is_placed_through_its_parent() {
        let before = start();
        let tracked = with_null(&before, -216.0, 0.0);
        // Sur le visage de gauche, puis lié au nul (qui garde l'image : position propre (0, 0)).
        // Sans la lecture du parent, le texte serait au centre du cadre, entre les deux visages.
        let after = text(
            vec![
                add_text("ai-1", "Rose", 90.0, -216.0, 0.0, 1, 5),
                json!({"type": "SetParent", "clips": ["ai-1"], "parent": "ai-null"}),
            ],
            &tracked,
        );
        let checks = run(&setup(&before, &after, Target::Left));
        assert!(!check(&checks, "text_off_faces").ok, "{checks:?}");
        assert!(check(&checks, "subject_follows").ok, "{checks:?}");
    }

    #[test]
    fn another_version_must_be_another_template() {
        assert!(variant_differs("hook_title", "punchy_title").ok);
        assert!(!variant_differs("hook_title", "hook_title").ok);
    }
}
