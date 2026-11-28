//! Lot 0.6-G : groupes et autolayout (docs/milestones/0.6-autolayout.md). Ce que le rendu
//! reçoit (`video_layers_at`, mesures du core : les formes sont mesurées exactement) et ce que
//! font les commandes.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::groups::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::video_layers_at;
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, TrimPath};
use editor_core::{Editor, Flicks};

fn rectangle(id: &str, track: &str, w: f32, h: f32, at: Flicks, x: f32, y: f32) -> Vec<Command> {
    vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new(track),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
        Command::AddShape(AddShape {
            id: ClipId::new(id),
            track: TrackId::new(track),
            at,
            duration: Some(s(5) - at),
            shape: ShapeSource {
                geometry: ShapeGeometry::Rectangle {
                    size: Animatable::Static(Vec2 { x: w, y: h }),
                    corner_radius: Animatable::Static(0.0),
                },
                fill: Some(ShapePaint::Solid {
                    color: "#E5484D".into(),
                }),
                stroke: None,
                trim: TrimPath::default(),
            },
            position: Some(Vec2 { x, y }),
            mode: None,
        }),
    ]
}

/// Trois rectangles a (100 × 50), b (200 × 80), c (60 × 60), chacun sur sa piste.
fn three(b_at: Flicks, positions: [(f32, f32); 3]) -> Editor {
    let mut e = editor();
    let mut commands = rectangle("a", "va", 100.0, 50.0, s(0), positions[0].0, positions[0].1);
    commands.extend(rectangle(
        "b",
        "vb",
        200.0,
        80.0,
        b_at,
        positions[1].0,
        positions[1].1,
    ));
    commands.extend(rectangle(
        "c",
        "vc",
        60.0,
        60.0,
        s(0),
        positions[2].0,
        positions[2].1,
    ));
    commands.push(Command::AddTrack(AddTrack {
        id: TrackId::new("vg"),
        kind: TrackKind::Video,
        index: Some(3),
        name: None,
    }));
    e.dispatch(&tx(commands)).unwrap();
    e
}

const SPREAD: [(f32, f32); 3] = [(-500.0, 0.0), (0.0, 0.0), (500.0, 0.0)];

fn row(gap: f32) -> AutoLayout {
    AutoLayout {
        gap: Animatable::Static(gap),
        ..AutoLayout::default()
    }
}

fn group(e: &mut Editor, id: &str, track: &str, clips: &[&str], layout: Option<AutoLayout>) {
    e.dispatch(&tx(vec![Command::AddGroup(AddGroup {
        id: ClipId::new(id),
        track: TrackId::new(track),
        clips: clips.iter().map(|c| ClipId::new(*c)).collect(),
        layout,
        guess: false,
        text_sizes: Vec::new(),
    })]))
    .unwrap();
}

/// Centre à l'écran d'un clip (pixels de séquence, origine au centre) à `t`.
fn seen(e: &Editor, id: &str, t: Flicks) -> Vec2 {
    let layers = video_layers_at(e.project().active().unwrap(), t);
    let layer = layers.iter().find(|l| l.clip.0 == id).unwrap();
    layer.parent.apply(layer.position)
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
}

#[track_caller]
fn assert_at(e: &Editor, id: &str, t: Flicks, x: f32, y: f32) {
    let got = seen(e, id, t);
    assert!(
        close(got, Vec2 { x, y }),
        "{id} at {t:?}: got ({}, {}), expected ({x}, {y})",
        got.x,
        got.y
    );
}

fn set_layout(e: &mut Editor, layout: AutoLayout) {
    e.dispatch(&tx(vec![Command::SetAutoLayout(SetAutoLayout {
        group: ClipId::new("g"),
        layout: Some(layout),
    })]))
    .unwrap();
}

#[test]
fn a_row_places_its_children_side_by_side_around_the_group_center() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    // Boîte des trois : x de -550 à 530, centre -10 ; rangée de 380 px centrée là.
    assert_at(&e, "a", s(1), -10.0 - 140.0, 0.0);
    assert_at(&e, "b", s(1), -10.0 + 20.0, 0.0);
    assert_at(&e, "c", s(1), -10.0 + 160.0, 0.0);
}

#[test]
fn a_column_stacks_its_children_and_aligns_them_across() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    set_layout(
        &mut e,
        AutoLayout {
            direction: LayoutDirection::Column,
            align_cross: LayoutAlign::Start,
            ..row(10.0)
        },
    );
    // Hauteur 50 + 10 + 80 + 10 + 60 = 210, largeur 200 ; tout aligné à gauche.
    assert_at(&e, "a", s(1), -10.0 - 50.0, -105.0 + 25.0);
    assert_at(&e, "b", s(1), -10.0, -105.0 + 60.0 + 40.0);
    assert_at(&e, "c", s(1), -10.0 - 70.0, 105.0 - 30.0);
}

#[test]
fn a_fixed_width_row_wraps_to_a_new_line() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    set_layout(
        &mut e,
        AutoLayout {
            wrap: true,
            cross_gap: 20.0,
            align_main: LayoutAlign::Start,
            width: Sizing {
                mode: SizeMode::Fixed,
                value: 300.0,
                min: None,
                max: None,
            },
            ..row(10.0)
        },
    );
    // a seul sur la 1re ligne (100 + 10 + 200 > 300), b et c sur la 2e ; hauteur 50 + 20 + 80 = 150.
    assert_at(&e, "a", s(1), -10.0 - 100.0, -50.0);
    assert_at(&e, "b", s(1), -10.0 - 50.0, 35.0);
    assert_at(&e, "c", s(1), -10.0 + 90.0, 35.0);
}

#[test]
fn an_auto_gap_spreads_the_free_space_between_the_children() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    set_layout(
        &mut e,
        AutoLayout {
            auto_gap: true,
            width: Sizing {
                mode: SizeMode::Fixed,
                value: 500.0,
                min: None,
                max: None,
            },
            ..row(10.0)
        },
    );
    assert_at(&e, "a", s(1), -10.0 - 200.0, 0.0);
    assert_at(&e, "b", s(1), -10.0 + 20.0, 0.0);
    assert_at(&e, "c", s(1), -10.0 + 220.0, 0.0);
}

#[test]
fn a_fill_child_takes_the_room_left_and_hugs_in_a_hug_group() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(0.0)));
    let fill = LayoutItem {
        width: Sizing {
            mode: SizeMode::Fill,
            value: 0.0,
            min: None,
            max: None,
        },
        ..LayoutItem::default()
    };
    e.dispatch(&tx(vec![Command::SetLayoutItem(SetLayoutItem {
        clip: ClipId::new("b"),
        item: Some(fill),
    })]))
    .unwrap();
    // Groupe « contenu » : « remplir » = son contenu (rien ne change).
    assert_at(&e, "c", s(1), -10.0 + 180.0 - 30.0, 0.0);
    set_layout(
        &mut e,
        AutoLayout {
            width: Sizing {
                mode: SizeMode::Fixed,
                value: 600.0,
                min: None,
                max: None,
            },
            ..row(0.0)
        },
    );
    // b prend 600 - 160 = 440 px : sa case est centrée en -200 + 220.
    assert_at(&e, "a", s(1), -10.0 - 250.0, 0.0);
    assert_at(&e, "b", s(1), -10.0 + 20.0, 0.0);
    assert_at(&e, "c", s(1), -10.0 + 270.0, 0.0);
}

#[test]
fn nested_groups_lay_out_inside_their_parent_layout() {
    let mut e = three(s(0), SPREAD);
    e.dispatch(&tx(vec![Command::AddTrack(AddTrack {
        id: TrackId::new("vh"),
        kind: TrackKind::Video,
        index: Some(4),
        name: None,
    })]))
    .unwrap();
    let column = AutoLayout {
        direction: LayoutDirection::Column,
        ..row(0.0)
    };
    group(&mut e, "inner", "vg", &["a", "b"], Some(column));
    group(&mut e, "g", "vh", &["inner", "c"], Some(row(10.0)));
    let inner = seen_group(&e, "inner");
    let outer = seen_group(&e, "g");
    // Colonne 200 × 130 puis c : rangée de 270, la colonne centrée en -35 du groupe.
    assert!(close(
        inner,
        Vec2 {
            x: outer.x - 35.0,
            y: outer.y
        }
    ));
    assert_at(&e, "a", s(1), inner.x, inner.y - 40.0);
    assert_at(&e, "b", s(1), inner.x, inner.y + 25.0);
    assert_at(&e, "c", s(1), outer.x + 105.0, outer.y);
}

/// Centre d'un groupe à l'écran : celui de son fond (posé pour le voir).
fn seen_group(e: &Editor, id: &str) -> Vec2 {
    let mut copy = e.clone();
    copy.dispatch(&tx(vec![Command::SetGroupBackground(SetGroupBackground {
        group: ClipId::new(id),
        background: Some(GroupBackground {
            fill: Some(ShapePaint::Solid {
                color: "#FFFFFF".into(),
            }),
            stroke: None,
            corner_radius: Animatable::Static(0.0),
        }),
    })]))
    .unwrap();
    seen(&copy, id, s(1))
}

#[test]
fn reserve_keeps_the_place_of_a_child_not_yet_shown_and_collapse_closes_up() {
    let mut e = three(s(1), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    // Réserver (par défaut) : la place de b est gardée avant son entrée, rien ne bouge.
    let early = seen(&e, "c", Flicks::from_seconds(0) + frames(3));
    assert!(close(early, seen(&e, "c", s(3))));
    set_layout(
        &mut e,
        AutoLayout {
            presence: Presence::Collapse,
            ..row(10.0)
        },
    );
    // Replier : sans b, a et c se resserrent (170 px) ; avec b, la rangée de 380 px.
    let g = -10.0;
    assert_at(&e, "a", frames(3), g - 35.0, 0.0);
    assert_at(&e, "c", frames(3), g + 55.0, 0.0);
    assert_at(&e, "c", s(3), g + 160.0, 0.0);
}

#[test]
fn collapse_slides_the_children_over_twelve_frames_and_the_same_instant_gives_the_same_place() {
    let mut e = three(s(1), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    set_layout(
        &mut e,
        AutoLayout {
            presence: Presence::Collapse,
            reflow: Reflow {
                frames: 12,
                easing: Easing::Linear,
            },
            ..row(10.0)
        },
    );
    let g = -10.0;
    // b entre à 1 s : c glisse de +55 à +160 en 12 images (linéaire ici), puis s'arrête.
    assert_at(&e, "c", s(1), g + 55.0, 0.0);
    assert_at(&e, "c", s(1) + frames(6), g + 55.0 + 105.0 / 2.0, 0.0);
    assert_at(&e, "c", s(1) + frames(12), g + 160.0, 0.0);
    // Déterministe : la place ne dépend que de l'instant (lecture, export, seek).
    let first = video_layers_at(e.project().active().unwrap(), s(1) + frames(4));
    let _ = video_layers_at(e.project().active().unwrap(), s(4));
    let again = video_layers_at(e.project().active().unwrap(), s(1) + frames(4));
    assert_eq!(first, again);
}

#[test]
fn the_keyframes_of_a_child_move_it_on_top_of_its_place() {
    let mut e = three(s(0), SPREAD);
    // Entrée : a monte de 100 px en 1 s, puis reste posé.
    e.dispatch(&tx(vec![
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("a"),
            prop: PropPath::Position,
            time: s(0),
            value: PropValue::Vec2(Vec2 {
                x: -500.0,
                y: 100.0,
            }),
            easing: Some(Easing::Linear),
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("a"),
            prop: PropPath::Position,
            time: s(1),
            value: PropValue::Vec2(Vec2 { x: -500.0, y: 0.0 }),
            easing: Some(Easing::Linear),
        }),
    ]))
    .unwrap();
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    // Posé (milieu du clip) : à sa place ; au début de l'entrée : 100 px plus bas.
    assert_at(&e, "a", s(3), -10.0 - 140.0, 0.0);
    assert_at(&e, "a", s(0), -10.0 - 140.0, 100.0);
    assert_at(&e, "a", Flicks(s(1).0 / 2), -10.0 - 140.0, 50.0);
}

#[test]
fn grouping_with_a_guessed_layout_moves_nothing() {
    // Une rangée à 100 px d'écart, centrée sur y = 40.
    let mut e = three(s(0), [(-300.0, 40.0), (-50.0, 40.0), (180.0, 40.0)]);
    let before: Vec<Vec2> = ["a", "b", "c"].map(|c| seen(&e, c, s(2))).to_vec();
    e.dispatch(&tx(vec![Command::AddGroup(AddGroup {
        id: ClipId::new("g"),
        track: TrackId::new("vg"),
        // Ordre de la liste volontairement faux : il est deviné par les places.
        clips: vec![ClipId::new("c"), ClipId::new("a"), ClipId::new("b")],
        layout: Some(AutoLayout::default()),
        guess: true,
        text_sizes: Vec::new(),
    })]))
    .unwrap();
    for (id, was) in ["a", "b", "c"].iter().zip(before) {
        assert!(close(seen(&e, id, s(2)), was), "{id} moved");
    }
    let g = clip(&e, "g");
    let ClipSource::Group(source) = &g.source else {
        panic!("not a group");
    };
    let layout = source.layout.as_ref().unwrap();
    assert_eq!(layout.direction, LayoutDirection::Row);
    assert_eq!(layout.gap, Animatable::Static(100.0));
    assert_eq!(item_of(clip(&e, "a")).order, 0);
    assert_eq!(item_of(clip(&e, "c")).order, 2);
}

#[test]
fn ungrouping_or_deleting_a_group_keeps_every_child_where_it_is_seen() {
    for delete in [false, true] {
        let mut e = three(s(0), SPREAD);
        group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
        // Le groupe tourne et se déplace : ses enfants avec lui.
        e.dispatch(&tx(vec![
            Command::SetClipProp(SetClipProp {
                clip: ClipId::new("g"),
                prop: PropPath::Rotation,
                value: PropValue::Number(30.0),
            }),
            Command::SetClipProp(SetClipProp {
                clip: ClipId::new("g"),
                prop: PropPath::Position,
                value: PropValue::Vec2(Vec2 { x: 100.0, y: -50.0 }),
            }),
        ]))
        .unwrap();
        let before: Vec<Vec2> = ["a", "b", "c"].map(|c| seen(&e, c, s(2))).to_vec();
        let command = if delete {
            Command::DeleteClips(DeleteClips {
                clips: vec![ClipId::new("g")],
                ripple: false,
            })
        } else {
            Command::Ungroup(Ungroup {
                group: ClipId::new("g"),
                keep_look: true,
                text_sizes: Vec::new(),
            })
        };
        e.dispatch(&tx(vec![command])).unwrap();
        assert!(!has_clip(&e, "g"));
        for (id, was) in ["a", "b", "c"].iter().zip(before) {
            assert!(
                close(seen(&e, id, s(2)), was),
                "{id} jumped (delete: {delete})"
            );
            assert!(clip(&e, id).props.parent.is_none());
        }
    }
}

#[test]
fn moving_a_group_moves_its_children_and_its_span_follows_them() {
    let mut e = three(s(1), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    assert_eq!(clip(&e, "g").timeline_start, s(0));
    assert_eq!(clip(&e, "g").duration, s(5));
    e.dispatch(&tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new("g"),
        track: None,
        at: s(2),
    })]))
    .unwrap();
    assert_eq!(clip(&e, "a").timeline_start, s(2));
    assert_eq!(clip(&e, "b").timeline_start, s(3));
    // Un enfant plus long : le groupe s'allonge avec lui.
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("b"),
        edge: Edge::End,
        delta: s(2),
        ripple: false,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "g").end(), s(9));
}

#[test]
fn invalid_layouts_too_many_children_and_too_deep_groups_are_refused() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    let bad = e.dispatch(&tx(vec![Command::SetAutoLayout(SetAutoLayout {
        group: ClipId::new("g"),
        layout: Some(row(-5.0)),
    })]));
    assert!(bad.is_err());
    let nan = e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("g"),
        prop: PropPath::LayoutGap,
        time: s(0),
        value: PropValue::Number(f32::NAN),
        easing: None,
    })]));
    assert!(nan.is_err());

    // Trop d'enfants : 257 formes d'une image, bout à bout sur une piste.
    let mut many = editor();
    let mut commands = vec![Command::AddTrack(AddTrack {
        id: TrackId::new("vg"),
        kind: TrackKind::Video,
        index: Some(0),
        name: None,
    })];
    let ids: Vec<ClipId> = (0..=MAX_CHILDREN)
        .map(|i| ClipId::new(format!("k{i}")))
        .collect();
    for (i, id) in ids.iter().enumerate() {
        let mut add = rectangle(&id.0, "s.v1", 10.0, 10.0, frames(i as i64), 0.0, 0.0);
        if let Command::AddShape(shape) = &mut add[1] {
            shape.duration = Some(frames(1));
        }
        commands.push(add.remove(1));
    }
    many.dispatch(&tx(commands)).unwrap();
    let too_many = many.dispatch(&tx(vec![Command::AddGroup(AddGroup {
        id: ClipId::new("g"),
        track: TrackId::new("vg"),
        clips: ids,
        layout: None,
        guess: false,
        text_sizes: Vec::new(),
    })]));
    assert!(too_many.is_err());

    // Trop profond : chaque groupe dans le suivant, sur sa piste.
    let mut deep = three(s(0), SPREAD);
    let mut inner = "a".to_owned();
    let mut refused = false;
    for level in 0..=MAX_GROUP_DEPTH {
        let id = format!("g{level}");
        let track = format!("t{level}");
        deep.dispatch(&tx(vec![Command::AddTrack(AddTrack {
            id: TrackId::new(&track),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        })]))
        .unwrap();
        let result = deep.dispatch(&tx(vec![Command::AddGroup(AddGroup {
            id: ClipId::new(&id),
            track: TrackId::new(&track),
            clips: vec![ClipId::new(&inner)],
            layout: None,
            guess: false,
            text_sizes: Vec::new(),
        })]));
        if result.is_err() {
            refused = level == MAX_GROUP_DEPTH;
            break;
        }
        inner = id;
    }
    assert!(refused, "the 9th nested group must be refused");
}

#[test]
fn a_group_background_is_a_rectangle_the_size_of_the_group_box() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    let mut layout = row(10.0);
    layout.padding = Padding {
        top: Animatable::Static(20.0),
        right: Animatable::Static(30.0),
        bottom: Animatable::Static(20.0),
        left: Animatable::Static(30.0),
    };
    set_layout(&mut e, layout);
    e.dispatch(&tx(vec![Command::SetGroupBackground(SetGroupBackground {
        group: ClipId::new("g"),
        background: Some(GroupBackground {
            fill: Some(ShapePaint::Solid {
                color: "#101010".into(),
            }),
            stroke: None,
            corner_radius: Animatable::Static(12.0),
        }),
    })]))
    .unwrap();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    // Le fond est dessiné SOUS les enfants (sa piste est plus basse).
    let order: Vec<&str> = layers.iter().map(|l| l.clip.0.as_str()).collect();
    assert_eq!(order.first(), Some(&"g"));
    let g = layers.iter().find(|l| l.clip.0 == "g").unwrap();
    let editor_core::playback::LayerContent::Shape(frame) = &g.content else {
        panic!("no background");
    };
    let xs: Vec<f32> = frame.path.points.iter().map(|p| p.position.x).collect();
    let ys: Vec<f32> = frame.path.points.iter().map(|p| p.position.y).collect();
    let width =
        xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min);
    let height =
        ys.iter().copied().fold(f32::MIN, f32::max) - ys.iter().copied().fold(f32::MAX, f32::min);
    // 380 + 2 × 30, 80 + 2 × 20.
    assert!((width - 440.0).abs() < 0.01 && (height - 120.0).abs() < 0.01);
}

/// Budget (0.6-autolayout §5) : 50 enfants rangés en moins de 0,2 ms par image (mesure en
/// release : `cargo test -p editor-core --release --test autolayout fifty -- --nocapture`).
/// Ici, une borne large qui tient aussi en debug.
#[test]
fn fifty_children_are_laid_out_within_the_frame_budget() {
    let mut e = editor();
    let mut commands = vec![Command::AddTrack(AddTrack {
        id: TrackId::new("vg"),
        kind: TrackKind::Video,
        index: Some(0),
        name: None,
    })];
    let mut ids = Vec::new();
    for i in 0..50 {
        let id = format!("k{i}");
        let mut add = rectangle(&id, &format!("t{i}"), 40.0, 20.0, s(0), i as f32, 0.0);
        commands.append(&mut add);
        ids.push(id);
    }
    e.dispatch(&tx(commands)).unwrap();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut layout = row(4.0);
    layout.wrap = true;
    layout.width = Sizing {
        mode: SizeMode::Fixed,
        value: 800.0,
        min: None,
        max: None,
    };
    group(&mut e, "g", "vg", &refs, Some(layout));
    let seq = e.project().active().unwrap();
    let rounds = 200;
    let started = std::time::Instant::now();
    for i in 0..rounds {
        let layouts = editor_core::autolayout::layouts_at(
            seq,
            frames(i % 100),
            &mut editor_core::autolayout::Estimate,
        );
        assert_eq!(layouts.offsets.len(), 50);
    }
    let per_frame = started.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds as u32);
    println!("autolayout : 50 enfants rangés en {per_frame:.4} ms par image");
    assert!(per_frame < 5.0, "{per_frame} ms");
}

#[test]
fn the_opacity_of_a_group_reaches_its_children() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
        clip: ClipId::new("g"),
        prop: PropPath::Opacity,
        value: PropValue::Number(0.5),
    })]))
    .unwrap();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    let a = layers.iter().find(|l| l.clip.0 == "a").unwrap();
    assert!((a.opacity - 0.5).abs() < 1e-6);
}

#[test]
fn first_on_top_draws_the_first_child_of_the_layout_above_the_others() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(0.0)));
    let order = |e: &Editor| -> Vec<String> {
        video_layers_at(e.project().active().unwrap(), s(1))
            .iter()
            .map(|l| l.clip.0.clone())
            .filter(|id| id != "g")
            .collect()
    };
    // Pistes : c en haut, puis b, puis a (dessinés de bas en haut : a, b, c).
    assert_eq!(order(&e), ["a", "b", "c"]);
    set_layout(
        &mut e,
        AutoLayout {
            first_on_top: true,
            ..row(0.0)
        },
    );
    assert_eq!(order(&e), ["c", "b", "a"]);
}

#[test]
fn a_clipping_group_masks_its_children_with_its_rounded_box() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b", "c"], Some(row(10.0)));
    e.dispatch(&tx(vec![Command::SetGroupBackground(SetGroupBackground {
        group: ClipId::new("g"),
        background: None,
    })]))
    .unwrap();
    // 200 px de large pour une rangée de 380 : a déborde à gauche, c sort à droite.
    let mut source = match &clip(&e, "g").source {
        ClipSource::Group(g) => g.as_ref().clone(),
        _ => panic!("not a group"),
    };

    let mut layout = row(10.0);
    layout.align_main = LayoutAlign::Center;
    layout.clip = true;
    layout.width = Sizing {
        mode: SizeMode::Fixed,
        value: 200.0,
        min: None,
        max: None,
    };
    source.layout = Some(layout);
    // Fond à coins arrondis : la zone du masque les reprend.
    source.background = Some(GroupBackground {
        fill: None,
        stroke: None,
        corner_radius: Animatable::Static(30.0),
    });
    let mut project = e.project().clone();
    let seq = project.sequences.get_mut(0).unwrap();
    for track in seq.tracks.iter_mut() {
        for c in track.clips.iter_mut() {
            if c.id.0 == "g" {
                c.source = ClipSource::Group(Box::new(source.clone()));
            }
        }
    }
    let layers = video_layers_at(project.active().unwrap(), s(1));
    // Rangée de 380 centrée dans 200 : a et b débordent, masqués par la boîte du groupe (200 de
    // large, coins de 30) au pixel par le rendu ; leur recadrage propre ne change pas. c, de 130
    // à 190, est entièrement dehors : pas dessiné.
    for id in ["a", "b"] {
        let layer = layers.iter().find(|l| l.clip.0 == id).unwrap();
        assert_eq!(layer.clip_boxes.len(), 1);
        let clip = layer.clip_boxes[0];
        assert!(clip.to_box.is_identity());
        assert!((clip.half.x - 100.0).abs() < 1e-3, "{clip:?}");
        assert!((clip.radius - 30.0).abs() < 1e-3);
        assert!(layer.crop.is_none());
    }
    assert!(!layers.iter().any(|l| l.clip.0 == "c"));
}

/// Deux textes (120 et 40 px) rangés en ligne, alignés sur leur ligne de base.
fn baseline_group() -> Editor {
    let mut e = editor();
    let text = |id: &str, track: &str, size: f32| {
        vec![
            Command::AddTrack(AddTrack {
                id: TrackId::new(track),
                kind: TrackKind::Video,
                index: Some(0),
                name: None,
            }),
            Command::AddTextClip(AddTextClip {
                id: ClipId::new(id),
                track: TrackId::new(track),
                at: s(0),
                duration: Some(s(5)),
                text: "Abc".into(),
                style: Some(editor_core::graphics::TextStylePatch {
                    font_size: Some(size),
                    ..Default::default()
                }),
                position: None,
                mode: None,
            }),
        ]
    };
    let mut commands = text("big", "t1", 120.0);
    commands.extend(text("small", "t2", 40.0));
    commands.push(Command::AddTrack(AddTrack {
        id: TrackId::new("vg"),
        kind: TrackKind::Video,
        index: Some(2),
        name: None,
    }));
    e.dispatch(&tx(commands)).unwrap();
    group(
        &mut e,
        "g",
        "vg",
        &["big", "small"],
        Some(AutoLayout {
            align_cross: LayoutAlign::Baseline,
            ..row(10.0)
        }),
    );
    e
}

#[test]
fn baseline_alignment_lines_up_texts_of_different_sizes() {
    let e = baseline_group();
    // Ligne de base estimée : milieu + 0,3 em (la même règle que le calcul).
    let base = |id: &str, size: f32| seen(&e, id, s(1)).y + 0.3 * size;
    assert!((base("big", 120.0) - base("small", 40.0)).abs() < 0.01);
}

#[test]
fn pasting_a_group_with_its_children_attaches_the_copies_to_the_copied_group() {
    let mut e = three(s(0), SPREAD);
    group(&mut e, "g", "vg", &["a", "b"], Some(row(10.0)));
    let seq = e.project().active().unwrap().clone();
    let pasted = |id: &str| {
        let track = seq
            .tracks
            .iter()
            .find(|t| t.clips.iter().any(|c| c.id.0 == id))
            .unwrap();
        PastedClip {
            track: track.id.clone(),
            clip: track.clips.iter().find(|c| c.id.0 == id).unwrap().clone(),
        }
    };
    e.dispatch(&tx(vec![Command::PasteClips(PasteClips {
        clips: vec![pasted("g"), pasted("a"), pasted("b")],
        new_id: ClipId::new("g2"),
        at: s(6),
        mode: None,
    })]))
    .unwrap();
    let copies = children_of(e.project().active().unwrap(), &ClipId::new("g2"));
    assert_eq!(copies.len(), 2);
    assert_eq!(
        children_of(e.project().active().unwrap(), &ClipId::new("g")).len(),
        2
    );
}

/// Ligne de base mesurée sur la police (l'app, `text_baseline`) : 0,2 em pour l'un, 0,45 em
/// pour l'autre, au lieu de l'estimation commune.
struct Fonts;

impl editor_core::autolayout::LayoutMeasure for Fonts {
    fn text_size(
        &mut self,
        _clip: &Clip,
        _text: &editor_core::graphics::TextSource,
    ) -> Option<Vec2> {
        None
    }
    fn media_size(&mut self, _media: &MediaId) -> Option<(u32, u32)> {
        None
    }
    fn text_baseline(
        &mut self,
        clip: &Clip,
        text: &editor_core::graphics::TextSource,
    ) -> Option<f32> {
        let ratio = if clip.id.0 == "big" { 0.2 } else { 0.45 };
        Some(ratio * text.style.font_size)
    }
}

#[test]
fn baseline_alignment_uses_the_baseline_measured_on_the_font() {
    let e = baseline_group();
    let layers = editor_core::playback::video_layers_measured(
        e.project().active().unwrap(),
        s(1),
        &mut Fonts,
    );
    let base = |id: &str, below: f32| {
        let layer = layers.iter().find(|l| l.clip.0 == id).unwrap();
        layer.parent.apply(layer.position).y + below
    };
    assert!((base("big", 0.2 * 120.0) - base("small", 0.45 * 40.0)).abs() < 0.01);
    // Pas la même place qu'avec l'estimation : la mesure compte.
    let estimated = seen(&e, "small", s(1)).y;
    assert!((base("small", 0.0) - estimated).abs() > 1.0);
}

#[test]
fn a_clipping_group_inside_a_clipping_group_masks_its_children_with_both_boxes() {
    let mut e = three(s(0), SPREAD);
    e.dispatch(&tx(vec![Command::AddTrack(AddTrack {
        id: TrackId::new("vh"),
        kind: TrackKind::Video,
        index: Some(4),
        name: None,
    })]))
    .unwrap();
    let column = AutoLayout {
        direction: LayoutDirection::Column,
        clip: true,
        ..row(0.0)
    };
    group(&mut e, "inner", "vg", &["a", "b"], Some(column));
    group(
        &mut e,
        "g",
        "vh",
        &["inner", "c"],
        Some(AutoLayout {
            clip: true,
            ..row(10.0)
        }),
    );
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    let boxes = |id: &str| {
        layers
            .iter()
            .find(|l| l.clip.0 == id)
            .unwrap()
            .clip_boxes
            .clone()
    };
    // a, dans la colonne (200 × 130) elle-même rangée en -35 dans la rangée (270 × 130) : sa
    // propre boîte d'abord, puis celle du groupe du dessus, vue depuis la colonne.
    let a = boxes("a");
    assert_eq!(a.len(), 2, "{a:?}");
    assert!(a[0].to_box.is_identity());
    assert!((a[0].half.x - 100.0).abs() < 1e-3 && (a[0].half.y - 65.0).abs() < 1e-3);
    assert!((a[1].half.x - 135.0).abs() < 1e-3 && (a[1].half.y - 65.0).abs() < 1e-3);
    assert!(close(a[1].to_box.offset, Vec2 { x: -35.0, y: 0.0 }));
    assert!((a[1].to_box.scale - 1.0).abs() < 1e-6);
    // c, enfant direct de la rangée : une seule boîte. La colonne elle-même est rognée par la
    // rangée (son fond le serait).
    assert_eq!(boxes("c").len(), 1);
    // Sans rogner dans la colonne : a n'a plus que la boîte de la rangée.
    e.dispatch(&tx(vec![Command::SetAutoLayout(SetAutoLayout {
        group: ClipId::new("inner"),
        layout: Some(AutoLayout {
            direction: LayoutDirection::Column,
            ..row(0.0)
        }),
    })]))
    .unwrap();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    let a = &layers.iter().find(|l| l.clip.0 == "a").unwrap().clip_boxes;
    assert_eq!(a.len(), 1);
    assert!(close(a[0].to_box.offset, Vec2 { x: -35.0, y: 0.0 }));
}
