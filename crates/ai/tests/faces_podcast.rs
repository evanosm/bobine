//! Qui est suivi sur un vrai podcast filmé (`bench/perception/media/podcast-live.faces.json`,
//! hors git, fait par le banc de Bob) : une ligne par seconde avec les visages, leur parole
//! mesurée aux lèvres et la personne suivie. Ignoré : `BOBINE_FACES_JSON` et la plage en secondes
//! (`BOBINE_FACES_RANGE=793-910`).
#![allow(clippy::unwrap_used)] // code de test

use editor_ai::faces::{self, Faces, Follow};

#[test]
#[ignore = "lit l'analyse des visages d'un vrai média (hors git)"]
fn who_is_followed_on_a_real_podcast() {
    let path = std::env::var("BOBINE_FACES_JSON").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bench/perception/media/podcast-live.faces.json"
        )
        .into()
    });
    let range = std::env::var("BOBINE_FACES_RANGE").unwrap_or_else(|_| "793-910".into());
    let (a, b) = range.split_once('-').unwrap();
    let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
    let all: Faces = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let first = (a * all.rate) as usize;
    let last = ((b * all.rate) as usize).min(all.frames.len());
    let part = Faces {
        frames: all.frames[first..last].to_vec(),
        start: 0,
        ..all.clone()
    };
    let picks = faces::follow(&part, Follow::Auto, None);
    let people = faces::people(&part);
    // Mouvement de la tête et parole aux lèvres de chaque personne, image après image (1 s).
    for (n, pair) in people.windows(2).enumerate().step_by(all.rate as usize) {
        let moves: Vec<String> = pair[1]
            .iter()
            .filter_map(|(p, b)| {
                let (_, a) = pair[0].iter().find(|(q, _)| q == p)?;
                Some(format!(
                    "p{p} head{:.3} talk{:.3}",
                    ((b.x - a.x).abs() + (b.y - a.y).abs()) / a.w,
                    b.talk
                ))
            })
            .collect();
        println!(
            "{:7.1} s  move {}",
            a + n as f64 / all.rate,
            moves.join(" ; ")
        );
    }
    for (n, (here, pick)) in people.iter().zip(&picks).enumerate() {
        if n % (all.rate as usize) != 0 {
            continue;
        }
        let seen: Vec<String> = here
            .iter()
            .map(|(p, f)| format!("p{p} x{:.2} w{:.2} talk{:.3}", f.x, f.w, f.talk))
            .collect();
        println!(
            "{:7.1} s  -> {:4}  | {}",
            a + n as f64 / all.rate,
            pick.map_or("-".into(), |s| format!("p{}", s.person)),
            seen.join(" ; ")
        );
    }
}

/// Le recadrage 9:16 d'un clip du vrai podcast (`BOBINE_FACES_RANGE`, défaut 793-910 s) :
/// chaque keyframe de position et le centre du cadre dans l'image source (fraction de la largeur).
#[test]
#[ignore = "lit l'analyse des visages d'un vrai média (hors git)"]
fn where_the_vertical_frame_looks_on_a_real_podcast() {
    use editor_core::command::Command;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::{Animatable, Project};
    use editor_core::{Flicks, Origin, Transaction, apply_transaction};
    use serde_json::json;
    let path = std::env::var("BOBINE_FACES_JSON").unwrap();
    let range = std::env::var("BOBINE_FACES_RANGE").unwrap_or_else(|_| "793-910".into());
    let (a, b) = range.split_once('-').unwrap();
    let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
    let all: Faces = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let s = |x: f64| (x * 705_600_000.0) as i64;
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let setup = vec![
        json!({"type": "SetSequenceSettings", "width": 1080, "height": 1920,
            "fps": {"num": 30, "den": 1}, "auto_settings": false}),
        json!({"type": "ImportMedia", "assets": [{"id": "m", "path": "/p.mp4", "fingerprint": "m"}]}),
        json!({"type": "SetMediaInfo", "media": "m", "info": {"kind": "video",
            "duration": s(2706.0), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "c", "media": "m", "track": "s.v1", "at": 0,
            "source_in": s(a), "duration": s(b - a)}),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: setup
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    let project = apply_transaction(&p, &tx).unwrap().project;
    let (valid, text) = editor_ai::agent::propose_preset_seen(
        &project,
        &json!({"label": "r", "preset": "layout.reframe", "clips": ["c"]}),
        "ai",
        Flicks(0),
        &|_, _| Ok(all.clone()),
        &|_| None,
    )
    .unwrap();
    println!("{text}");
    let after = apply_transaction(&project, &valid.transaction)
        .unwrap()
        .project;
    let clip = &after.active().unwrap().tracks[0].clips[0];
    let Animatable::Static(scale) = clip.props.transform.scale else {
        panic!()
    };
    let w = 1080.0 * scale as f64;
    println!("largeur du cadre dans la source : {:.3}", 1080.0 / w);
    if let Animatable::Keyframed(keys) = &clip.props.transform.position {
        for k in keys.iter() {
            println!(
                "{:7.2} s  x{:7.1}  centre {:.2}  {:?}",
                a + k.time.0 as f64 / 705_600_000.0,
                k.value.x,
                0.5 - k.value.x as f64 / w,
                k.easing
            );
        }
    }
}
