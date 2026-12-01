//! Recadrage vertical sur le visage (`apply_preset` `layout.reframe`) : un entretien 16:9 dans
//! une séquence 9:16 suit le visage avec des keyframes de position, sans ressort, les yeux vers
//! 27 % de la hauteur. Visages synthétiques (aucune image) : le calcul seulement.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent;
use editor_ai::faces::{Face, Faces, RATE, VERSION};
use editor_core::command::Command;
use editor_core::editor::Editor;
use editor_core::ids::{ProjectId, SequenceId};
use editor_core::model::{Animatable, Clip, Easing, Project, Vec2};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::json;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Séquence 1080 × 1920, un clip de 10 s d'un média 1920 × 1080, pris à 5 s du média.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        json!({"type": "SetSequenceSettings", "width": 1080, "height": 1920,
            "fps": {"num": 30, "den": 1}, "auto_settings": false}),
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "C:/rushes/podcast.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(60), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "itw1", "media": "itw", "track": "s.v1", "at": 0,
            "source_in": seconds(5), "duration": seconds(10)}),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    apply_transaction(&p, &tx).unwrap().project
}

fn face(x: f32, eyes: f32, talk: f32) -> Face {
    Face {
        x,
        y: eyes + 0.06,
        w: 0.12,
        h: 0.24,
        eyes,
        mouth: [x - 0.03, eyes + 0.12, x + 0.03, eyes + 0.12],
        score: 0.9,
        talk,
    }
}

/// Une minute de média à `RATE` images par seconde ; `at(seconde)` donne les visages.
fn faces(at: impl Fn(f64) -> Vec<Face>) -> Faces {
    Faces {
        version: VERSION,
        rate: RATE,
        start: 0,
        frames: (0..(60.0 * RATE) as usize)
            .map(|n| at(n as f64 / RATE))
            .collect(),
    }
}

fn clip<'a>(project: &'a Project, id: &str) -> &'a Clip {
    project
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
        .unwrap()
}

fn reframed(measured: Faces, layout: serde_json::Value) -> (Project, String) {
    let before = project();
    let (valid, text) = agent::propose_preset_seen(
        &before,
        &json!({"label": "Recadrage", "preset": "layout.reframe", "clips": ["itw1"],
            "layout": layout}),
        "ai-1",
        Flicks(0),
        &|media, _| {
            (media == "itw")
                .then(|| measured.clone())
                .ok_or_else(|| "no faces".to_string())
        },
        &|_| None,
    )
    .unwrap();
    let mut editor = Editor::new(before.clone());
    editor.dispatch(&valid.transaction).unwrap();
    (editor.project().clone(), text)
}

/// Où tombe le visage à l'écran (fraction de la largeur, des yeux sur la hauteur) pour une
/// position du clip : média ajusté dans le cadre (1080 × 607,5) puis mis à l'échelle.
fn on_screen(clip: &Clip, position: Vec2, face: (f32, f32)) -> (f64, f64) {
    let Animatable::Static(scale) = clip.props.transform.scale else {
        panic!("scale is fixed")
    };
    let (w, h) = (1080.0 * scale as f64, 607.5 * scale as f64);
    let x = position.x as f64 + (face.0 as f64 - 0.5) * w;
    let y = position.y as f64 + (face.1 as f64 - 0.5) * h;
    ((x + 540.0) / 1080.0, (y + 960.0) / 1920.0)
}

#[test]
fn a_still_speaker_is_centered_with_the_eyes_near_a_quarter_of_the_height() {
    let (after, text) = reframed(faces(|_| vec![face(0.3, 0.4, 0.0)]), json!(null));
    let itw = clip(&after, "itw1");
    let Animatable::Static(position) = itw.props.transform.position else {
        panic!("a still face needs no keyframe")
    };
    let (x, eyes) = on_screen(itw, position, (0.3, 0.4));
    assert!((x - 0.5).abs() < 0.01, "face at {x}");
    assert!((0.20..=0.30).contains(&eyes), "eyes at {eyes}");
    assert!(text.contains("1 person(s) followed"), "{text}");
}

#[test]
fn a_moving_face_is_followed_with_ease_out_moves_only() {
    // Le visage marche de 0,3 à 0,7 de la largeur entre 8 et 9 s du média (3 à 4 s du clip).
    let (after, _) = reframed(
        faces(|t| {
            let x = 0.3 + 0.4 * ((t - 8.0).clamp(0.0, 1.0) as f32);
            vec![face(x, 0.35, 0.0)]
        }),
        json!(null),
    );
    let itw = clip(&after, "itw1");
    let Animatable::Keyframed(keys) = &itw.props.transform.position else {
        panic!("a moving face is followed with keyframes")
    };
    assert!(keys.len() >= 3, "{keys:?}");
    assert!(
        keys.iter()
            .all(|k| matches!(k.easing, Easing::Hold | Easing::EaseOut))
    );
    let first = on_screen(itw, keys[0].value, (0.3, 0.35));
    let last = on_screen(itw, keys.last().unwrap().value, (0.7, 0.35));
    assert!((first.0 - 0.5).abs() < 0.02 && (last.0 - 0.5).abs() < 0.02);
    // Le cadre part après le déplacement (3 s dans le clip), jamais avant.
    let start = keys.iter().find(|k| k.easing == Easing::EaseOut).unwrap();
    assert!(start.time.0 >= seconds(3), "{:?}", start.time);
    assert!(start.time.0 <= seconds(4), "{:?}", start.time);
}

#[test]
fn with_two_people_the_frame_cuts_to_whoever_talks() {
    // A (gauche) parle jusqu'à 10 s du média, puis B (droite).
    let (after, text) = reframed(
        faces(|t| {
            let (a, b) = if t < 10.0 { (0.03, 0.0) } else { (0.0, 0.03) };
            vec![face(0.25, 0.35, a), face(0.75, 0.35, b)]
        }),
        json!({"follow": "auto"}),
    );
    let itw = clip(&after, "itw1");
    let Animatable::Keyframed(keys) = &itw.props.transform.position else {
        panic!("two speakers give keyframes")
    };
    // Une coupe nette (Hold) au changement : d'abord A au centre, puis B.
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_eq!(keys[0].easing, Easing::Hold);
    assert!((on_screen(itw, keys[0].value, (0.25, 0.35)).0 - 0.5).abs() < 0.02);
    assert!((on_screen(itw, keys[1].value, (0.75, 0.35)).0 - 0.5).abs() < 0.02);
    assert!(keys[1].time.0 > seconds(5) && keys[1].time.0 < seconds(7));
    assert!(text.contains("2 person(s) followed, 1 cut(s)"), "{text}");
}

#[test]
fn reframing_without_a_face_is_refused_with_a_reason() {
    let before = project();
    let error = agent::propose_preset_seen(
        &before,
        &json!({"label": "Recadrage", "preset": "layout.reframe", "clips": ["itw1"]}),
        "ai-1",
        Flicks(0),
        &|_, _| Ok(faces(|_| Vec::new())),
        &|_| None,
    )
    .unwrap_err();
    assert!(error.contains("no face found"), "{error}");
    // Sans hôte qui mesure les visages : refus clair aussi.
    let error = agent::propose_preset(
        &before,
        &json!({"label": "Recadrage", "preset": "layout.reframe", "clips": ["itw1"]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap_err();
    assert!(error.contains("faces are not measured here"), "{error}");
}

/// Le projet avec deux micros (un clip audio par personne, mêmes 10 s que la vidéo) : A sur la
/// piste `a1`, B sur une piste ajoutée.
fn project_with_mics() -> Project {
    let mut commands = vec![json!({"type": "AddTrack", "id": "a2", "kind": "audio"})];
    for (media, clip, track) in [("ma", "ma1", "s.a1"), ("mb", "mb1", "a2")] {
        commands.push(json!({"type": "ImportMedia", "assets": [{"id": media,
            "path": format!("C:/rushes/{media}.wav"), "fingerprint": media}]}));
        commands.push(
            json!({"type": "SetMediaInfo", "media": media, "info": {"kind": "audio",
            "duration": seconds(60), "width": 0, "height": 0,
            "fps": {"num": 30, "den": 1}, "audio_streams": 1}}),
        );
        commands.push(
            json!({"type": "AddClip", "id": clip, "media": media, "track": track,
            "at": 0, "source_in": seconds(5), "duration": seconds(10)}),
        );
    }
    let tx = Transaction {
        label: "mics".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    apply_transaction(&project(), &tx).unwrap().project
}

/// Volumes (dixièmes de seconde) : A parle jusqu'à 10 s du média, B ensuite ; chaque micro capte
/// l'autre 20 dB plus bas.
fn mic_levels(media: &str) -> Option<Vec<f32>> {
    let a_first = media == "ma";
    Some(
        (0..600)
            .map(|k| {
                let a_speaks = k < 100;
                if a_speaks == a_first { -20.0 } else { -40.0 }
            })
            .collect(),
    )
}

fn reframed_by_voice(layout: serde_json::Value) -> (Project, String) {
    let before = project_with_mics();
    // Les lèvres affirment l'inverse de la voix (B parle d'abord) : la voix doit primer.
    let measured = faces(|t| {
        let (a, b) = if t < 10.0 { (0.0, 0.03) } else { (0.03, 0.0) };
        vec![face(0.25, 0.35, a), face(0.75, 0.35, b)]
    });
    let (valid, text) = agent::propose_preset_seen(
        &before,
        &json!({"label": "Recadrage", "preset": "layout.reframe", "clips": ["itw1"],
            "layout": layout}),
        "ai-1",
        Flicks(0),
        &|media, _| {
            (media == "itw")
                .then(|| measured.clone())
                .ok_or_else(|| "no faces".to_string())
        },
        &mic_levels,
    )
    .unwrap();
    let mut editor = Editor::new(before.clone());
    editor.dispatch(&valid.transaction).unwrap();
    (editor.project().clone(), text)
}

#[test]
fn with_one_mic_per_person_the_voice_decides_who_is_followed_not_the_lips() {
    let (after, text) = reframed_by_voice(json!({"mics": ["ma1", "mb1"]}));
    let itw = clip(&after, "itw1");
    let Animatable::Keyframed(keys) = &itw.props.transform.position else {
        panic!("two speakers give keyframes")
    };
    // Micro 0 = personne de gauche (0,25) d'abord, puis micro 1 = droite (0,75) vers 5 s du clip.
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!((on_screen(itw, keys[0].value, (0.25, 0.35)).0 - 0.5).abs() < 0.02);
    assert!((on_screen(itw, keys[1].value, (0.75, 0.35)).0 - 0.5).abs() < 0.02);
    assert!(
        keys[1].time.0 > seconds(4) && keys[1].time.0 < seconds(7),
        "{:?}",
        keys[1].time
    );
    assert!(text.contains("by voice"), "{text}");
}

#[test]
fn with_a_single_mic_the_lips_still_decide() {
    // Un seul micro ne dit pas qui parle : les lèvres (B d'abord) gardent la main.
    let (after, _) = reframed_by_voice(json!({"mics": ["ma1"]}));
    let itw = clip(&after, "itw1");
    let Animatable::Keyframed(keys) = &itw.props.transform.position else {
        panic!("two speakers give keyframes")
    };
    assert!((on_screen(itw, keys[0].value, (0.75, 0.35)).0 - 0.5).abs() < 0.02);
}

#[test]
fn only_the_material_of_the_reframed_clip_is_analysed_with_one_second_around() {
    let before = project();
    let shown = clip(&before, "itw1");
    let (from, to) = shown.material_range();
    let asked = std::cell::RefCell::new(Vec::new());
    let measured = faces(|_| Vec::new());
    let _ = agent::propose_preset_seen(
        &before,
        &json!({"label": "Recadrage", "preset": "layout.reframe", "clips": ["itw1"]}),
        "ai-1",
        Flicks(0),
        &|media, range| {
            asked.borrow_mut().push((media.to_string(), range));
            Ok(measured.clone())
        },
        &|_| None,
    );
    let second = Flicks::from_seconds(1);
    assert_eq!(
        asked.into_inner(),
        [(
            "itw".to_string(),
            ((from - second).max(Flicks::ZERO), to + second)
        )]
    );
}
