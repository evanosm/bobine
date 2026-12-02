//! Recadrage vertical sur le visage (P1-4 des manques TikTok, 2026-11-30) : un clip plus large
//! que sa séquence (16:9 dans une séquence 9:16) couvre le cadre et suit le visage principal, ou
//! celui qui parle, avec des keyframes de `position`. Même calcul pour Bob (`apply_preset`
//! `layout.reframe`), le MCP et le geste « Recadrer sur le visage » de l'app (IPC `plan_reframe`).
//!
//! Qui parle : au mouvement des lèvres (`faces::follow`) ; quand chaque personne a son micro
//! (`layout.mics`), aux tours de parole des micros (`speakers::voice_of`), avec la règle
//! d'association de `faces::Voiced` (micros de gauche à droite de l'image).
//!
//! Le mouvement est celui d'un cadreur calme, jamais un ressort :
//! - le cadre ne bouge pas tant que le visage reste dans une zone morte (6 % de la largeur) ;
//! - sorti de cette zone pendant 0,4 s, il le rejoint en 0,8 s, en `ease_out` ;
//! - au changement de personne suivie (une autre parle), coupe franche (`hold`), comme un
//!   changement de caméra ; `faces::follow` garde 2 s au moins sur chaque personne.
//!
//! Hauteur : les yeux à 27 % de la hauteur du cadre (bande de 20 à 30 % vue sur les vidéos
//! étudiées) ; un zoom de 1,5 au plus sur la couverture, fixe sur tout le clip, donne la place
//! de descendre l'image quand les yeux sont bas dans la source. Repères comme `layouts.rs`
//! (média ajusté DANS le cadre à l'échelle 1, position en pixels de séquence depuis le centre).

use crate::faces::{Faces, Follow, Subject, Voiced, follow};
use crate::speakers::Voice;
use editor_core::Flicks;
use editor_core::model::{Animatable, Clip, Easing, Project, Sequence, Vec2};
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

/// Hauteur visée des yeux, en fraction de la hauteur du cadre (depuis le haut).
pub const EYES: f64 = 0.27;
/// Zoom au plus au-delà de la couverture du cadre (au-delà, l'image devient floue).
const MAX_ZOOM: f64 = 1.5;
/// Zone morte, en fraction de la largeur et de la hauteur du cadre.
const DEAD_X: f64 = 0.06;
const DEAD_Y: f64 = 0.04;
/// Saut du cadre, en fraction de sa largeur, au-delà duquel c'est un changement de plan.
const JUMP: f64 = 0.3;
/// Images d'analyse (à `faces::RATE`) hors de la zone morte avant de bouger (0,4 s).
const PERSIST: usize = 2;
/// Durée d'un mouvement du cadre, en images d'analyse (0,8 s).
const MOVE: usize = 4;
/// Lissage : médiane sur ±2 images d'analyse (environ 1 s).
const SMOOTH: usize = 2;

/// Ce que le recadrage a fait, pour Bob et l'UI.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub people: usize,
    pub cuts: usize,
    pub moves: usize,
}

/// Lit le mode de suivi (`auto`, `main`, `speaker`).
pub fn follow_mode(name: Option<&str>) -> Result<Follow, String> {
    match name.unwrap_or("auto") {
        "auto" => Ok(Follow::Auto),
        "main" => Ok(Follow::Main),
        "speaker" => Ok(Follow::Speaker),
        other => Err(format!("unknown follow `{other}`: auto, main or speaker")),
    }
}

/// Les commandes qui recadrent `clip` sur le visage suivi : `ClearAnimation` de son cadre
/// animé, échelle, recadrage remis à zéro, puis keyframes de position (ou une position fixe).
pub fn build(
    sequence: &Sequence,
    project: &Project,
    clip: &Clip,
    faces: &Faces,
    mode: Follow,
    voice: Option<&Voice>,
) -> Result<(Vec<Value>, Summary), String> {
    let id = &clip.id.0;
    let info = clip
        .media()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.info.as_ref())
        .filter(|i| i.width > 0 && i.height > 0)
        .ok_or_else(|| format!("clip `{id}` shows no picture: reframing needs a video"))?;
    let (sw, sh) = (sequence.width as f64, sequence.height as f64);
    let fit = (sw / info.width as f64).min(sh / info.height as f64);
    let (fw, fh) = (info.width as f64 * fit, info.height as f64 * fit);
    let cover = (sw / fw).max(sh / fh);
    if fw * cover <= sw + 1.0 {
        return Err(format!(
            "clip `{id}` is not wider than the sequence: nothing to reframe (use a 9:16 sequence)"
        ));
    }
    // Le visage suivi à chaque image d'analyse du clip (temps local du clip).
    let step = (FLICKS_PER_SECOND as f64 / faces.rate) as i64;
    // Qui parle d'après les micros, pour chaque image d'analyse du MÉDIA (le clip la place sur
    // la timeline par son propre décalage et sa vitesse).
    let voiced = voice.map(|v| Voiced {
        mics: v.mics,
        speaking: (0..faces.frames.len())
            .map(|n| {
                let media = Flicks(faces.start + n as i64 * step);
                let at = clip.timeline_start + clip.local_at_source(media);
                v.speaker_at(at.0 as f64 / FLICKS_PER_SECOND as f64)
            })
            .collect(),
    });
    let picks = follow(faces, mode, voiced.as_ref());
    let mut samples: Vec<(Flicks, Option<Subject>)> = Vec::new();
    let mut local = 0i64;
    while local < clip.duration.0 {
        let media = clip.source_time_at(Flicks(local)).0;
        let index = ((media - faces.start) as f64 / step as f64).round();
        let subject = if index >= 0.0 {
            picks.get(index as usize).copied().flatten()
        } else {
            None
        };
        samples.push((Flicks(local), subject));
        local += step;
    }
    let seen: Vec<Subject> = samples.iter().filter_map(|(_, s)| *s).collect();
    if seen.is_empty() {
        return Err(format!("no face found in clip `{id}`: nothing to follow"));
    }
    // Zoom fixe : assez pour que les yeux (médiane) puissent monter à `EYES`.
    let mut eyes: Vec<f64> = seen.iter().map(|s| f64::from(s.face.eyes)).collect();
    eyes.sort_by(f64::total_cmp);
    let median_eyes = eyes[eyes.len() / 2];
    let zoom = ((1.0 - EYES) / (1.0 - median_eyes).max(0.01)).clamp(1.0, MAX_ZOOM);
    let scale = cover * zoom;
    let (w, h) = (fw * scale, fh * scale);
    let (room_x, room_y) = (((w - sw) / 2.0).max(0.0), ((h - sh) / 2.0).max(0.0));
    let place = |s: &Subject| -> (f64, f64) {
        let x = -(f64::from(s.face.x) - 0.5) * w;
        let y = (-sh / 2.0 + EYES * sh) - (f64::from(s.face.eyes) - 0.5) * h;
        (x.clamp(-room_x, room_x), y.clamp(-room_y, room_y))
    };
    // Trous (personne à l'image) : la dernière place connue, la première au début.
    let first = seen[0];
    let mut last = first;
    let filled: Vec<Subject> = samples
        .iter()
        .map(|(_, s)| {
            if let Some(s) = s {
                last = *s;
            }
            last
        })
        .collect();
    let targets: Vec<(f64, f64)> = filled.iter().map(place).collect();
    let person: Vec<usize> = filled.iter().map(|s| s.person).collect();
    let smooth: Vec<(f64, f64)> = (0..targets.len())
        .map(|n| {
            let (from, to) = (
                n.saturating_sub(SMOOTH),
                (n + SMOOTH).min(targets.len() - 1),
            );
            let same: Vec<usize> = (from..=to).filter(|m| person[*m] == person[n]).collect();
            let median = |pick: fn(&(f64, f64)) -> f64| {
                let mut v: Vec<f64> = same.iter().map(|m| pick(&targets[*m])).collect();
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            (median(|t| t.0), median(|t| t.1))
        })
        .collect();
    let keys = camera_keys(&smooth, &person, sw * DEAD_X, sh * DEAD_Y);
    let summary = Summary {
        people: {
            let mut p = person.clone();
            p.sort_unstable();
            p.dedup();
            p.len()
        },
        cuts: person.windows(2).filter(|w| w[0] != w[1]).count(),
        moves: keys
            .iter()
            .filter(|k| matches!(k.easing, Easing::EaseOut))
            .count(),
    };

    let mut commands = Vec::new();
    let animated = [
        (
            "position",
            matches!(clip.props.transform.position, Animatable::Keyframed(_)),
        ),
        (
            "scale",
            matches!(clip.props.transform.scale, Animatable::Keyframed(_)),
        ),
        (
            "scale_xy",
            matches!(clip.props.transform.scale_xy, Animatable::Keyframed(_)),
        ),
    ];
    for (prop, keyed) in animated {
        if keyed {
            commands.push(json!({"type": "ClearAnimation", "clip": id, "prop": prop}));
        }
    }
    let round = |v: f64| ((v * 10_000.0).round() / 10_000.0) as f32;
    commands
        .push(json!({"type": "SetClipProp", "clip": id, "prop": "scale", "value": round(scale)}));
    commands.push(
        json!({"type": "SetClipProp", "clip": id, "prop": "scale_xy", "value": {"x": 1, "y": 1}}),
    );
    commands.push(
        json!({"type": "SetCrop", "clips": [id], "crop": {"left": 0, "top": 0,
        "right": 0, "bottom": 0, "radius": 0}}),
    );
    let vec2 = |(x, y): (f64, f64)| Vec2 {
        x: x.round() as f32,
        y: y.round() as f32,
    };
    if keys.len() == 1 {
        commands.push(
            json!({"type": "SetClipProp", "clip": id, "prop": "position",
            "value": vec2(keys[0].value)}),
        );
    } else {
        for key in &keys {
            commands.push(
                json!({"type": "SetKeyframe", "clip": id, "prop": "position",
                "time": samples[key.at].0.0, "value": vec2(key.value),
                "easing": serde_json::to_value(key.easing).unwrap_or(Value::Null)}),
            );
        }
    }
    Ok((commands, summary))
}

/// Une keyframe du cadre : image d'analyse, position, courbe vers la suivante.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    at: usize,
    value: (f64, f64),
    easing: Easing,
}

/// Le cadreur : tient sa place, rejoint le visage sorti de la zone morte en `MOVE` images
/// (`ease_out`), coupe net quand la personne suivie change.
fn camera_keys(smooth: &[(f64, f64)], person: &[usize], dead_x: f64, dead_y: f64) -> Vec<Key> {
    let n = smooth.len();
    let mut keys = vec![Key {
        at: 0,
        value: smooth[0],
        easing: Easing::Hold,
    }];
    let mut current = smooth[0];
    let beyond = |m: usize, from: (f64, f64)| {
        (smooth[m].0 - from.0).abs() > dead_x || (smooth[m].1 - from.1).abs() > dead_y
    };
    // Un saut de plus de `JUMP` largeurs de cadre d'une image d'analyse à la suivante est un
    // changement de plan du montage (même « personne » revue ailleurs) : coupe franche, jamais un
    // glissement qui traverse le vide entre deux personnes.
    let jumps = |m: usize| (smooth[m].0 - smooth[m - 1].0).abs() > dead_x / DEAD_X * JUMP;
    let mut i = 1;
    while i < n {
        if person[i] != person[i - 1] || jumps(i) {
            current = smooth[i];
            keys.push(Key {
                at: i,
                value: current,
                easing: Easing::Hold,
            });
            i += 1;
            continue;
        }
        // Fin du plan sur cette personne : un mouvement ne la dépasse jamais.
        let run_end = (i..n)
            .take_while(|m| person[*m] == person[i])
            .last()
            .unwrap_or(i);
        let persists = i + PERSIST - 1 <= run_end && (i..i + PERSIST).all(|m| beyond(m, current));
        if persists {
            let end = (i + MOVE).min(run_end);
            if end > i {
                let target = smooth[end];
                // Le départ remplace la keyframe posée au même instant (fin d'un mouvement).
                if keys.last().is_some_and(|k| k.at == i) {
                    keys.pop();
                }
                keys.push(Key {
                    at: i,
                    value: current,
                    easing: Easing::EaseOut,
                });
                keys.push(Key {
                    at: end,
                    value: target,
                    easing: Easing::Hold,
                });
                current = target;
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_face_gives_a_single_key() {
        let smooth = vec![(10.0, 0.0); 20];
        let keys = camera_keys(&smooth, &[0; 20], 60.0, 70.0);
        assert_eq!(keys.len(), 1);
    }

    #[test]
    fn small_drifts_stay_inside_the_dead_zone() {
        let smooth: Vec<(f64, f64)> = (0..20).map(|n| ((n % 3) as f64 * 20.0, 0.0)).collect();
        assert_eq!(camera_keys(&smooth, &[0; 20], 60.0, 70.0).len(), 1);
    }

    #[test]
    fn a_face_that_walks_away_is_joined_with_an_ease_out_move() {
        let mut smooth = vec![(0.0, 0.0); 5];
        smooth.extend(vec![(300.0, 0.0); 15]);
        let keys = camera_keys(&smooth, &[0; 20], 60.0, 70.0);
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[1].easing, Easing::EaseOut);
        assert_eq!(keys[1].value, (0.0, 0.0));
        assert_eq!(keys[2].value, (300.0, 0.0));
        // Le mouvement dure `MOVE` images, jamais une coupe.
        assert_eq!(keys[2].at - keys[1].at, MOVE);
    }

    #[test]
    fn a_new_speaker_is_a_clean_cut() {
        let mut smooth = vec![(-300.0, 0.0); 10];
        smooth.extend(vec![(300.0, 0.0); 10]);
        let mut person = vec![0; 10];
        person.extend(vec![1; 10]);
        let keys = camera_keys(&smooth, &person, 60.0, 70.0);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].easing, Easing::Hold);
        assert_eq!((keys[1].at, keys[1].value), (10, (300.0, 0.0)));
    }

    #[test]
    fn a_shot_change_of_the_same_person_is_a_clean_cut_never_a_slide_through_the_gap() {
        // Même « personne » revue à l'autre bout de l'image après un changement de plan.
        let mut smooth = vec![(400.0, 0.0); 10];
        smooth.extend(vec![(-400.0, 0.0); 10]);
        let keys = camera_keys(&smooth, &[0; 20], 60.0, 70.0);
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|k| k.easing == Easing::Hold));
        assert_eq!((keys[1].at, keys[1].value), (10, (-400.0, 0.0)));
    }

    #[test]
    fn no_spring_easing_is_ever_used() {
        let smooth: Vec<(f64, f64)> = (0..60).map(|n| ((n / 6) as f64 * 100.0, 0.0)).collect();
        let keys = camera_keys(&smooth, &[0; 60], 60.0, 70.0);
        assert!(keys.len() > 2);
        assert!(
            keys.iter()
                .all(|k| matches!(k.easing, Easing::Hold | Easing::EaseOut))
        );
    }
}
