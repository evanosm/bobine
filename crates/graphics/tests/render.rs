//! Le moteur de texte et de formes (V3) : déterminisme et réglages visibles dans les pixels.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_core::graphics::*;
use editor_graphics::*;

/// Nombre de pixels couverts (alpha > 0).
fn ink(raster: &Raster) -> usize {
    raster.pixels.chunks(4).filter(|p| p[3] > 0).count()
}

fn render(renderer: &mut Renderer, text: &str, style: &TextStyle, looks: &[UnitLook]) -> Raster {
    renderer.render_text(&TextRequest {
        text,
        style,
        looks,
        scale: 1.0,
        animators: &[],
        extent: Default::default(),
        path: None,
    })
}

#[test]
fn the_same_text_at_the_same_instant_gives_the_same_pixels() {
    let mut style = TextStyle::default();
    style.stroke.enabled = true;
    style.shadow.enabled = true;
    let looks = reveal_looks(0.6, 4, RevealEffect::Pop, style.font_size);
    // Deux moteurs distincts, comme le viewer et l'export.
    let a = render(&mut Renderer::new(), "CECI EST UN TEST", &style, &looks);
    let b = render(&mut Renderer::new(), "CECI EST UN TEST", &style, &looks);
    assert_eq!(a, b);
    assert!(ink(&a) > 1000);
}

#[test]
fn an_outline_and_a_shadow_add_ink_around_the_letters() {
    let mut renderer = Renderer::new();
    let plain = TextStyle::default();
    let mut outlined = plain.clone();
    outlined.stroke.enabled = true;
    let mut shadowed = outlined.clone();
    shadowed.shadow.enabled = true;
    let a = ink(&render(&mut renderer, "Titre", &plain, &[]));
    let b = ink(&render(&mut renderer, "Titre", &outlined, &[]));
    let c = ink(&render(&mut renderer, "Titre", &shadowed, &[]));
    assert!(b > a && c > b, "{a} {b} {c}");
}

#[test]
fn a_word_background_leaves_the_gap_between_words_that_a_line_background_fills() {
    let mut renderer = Renderer::new();
    let with = |shape| TextStyle {
        background: BackgroundStyle {
            enabled: true,
            color: "#FFFFFF".into(),
            shape,
            padding: 4.0,
            corner_radius: 8.0,
        },
        ..TextStyle::default()
    };
    let text = "Mot          mot";
    let none = ink(&render(&mut renderer, text, &TextStyle::default(), &[]));
    let words = ink(&render(
        &mut renderer,
        text,
        &with(BackgroundShape::Word),
        &[],
    ));
    let line = ink(&render(
        &mut renderer,
        text,
        &with(BackgroundShape::Line),
        &[],
    ));
    assert!(words > none, "chaque mot a son fond : {none} {words}");
    assert!(
        line > words,
        "la ligne remplit l'espace entre les mots : {words} {line}"
    );
}

#[test]
fn a_heavier_weight_of_a_variable_font_draws_thicker_letters() {
    let mut renderer = Renderer::new();
    let light = TextStyle {
        font_weight: 300,
        ..TextStyle::default()
    };
    let black = TextStyle {
        font_weight: 900,
        ..light.clone()
    };
    let a = ink(&render(&mut renderer, "Montserrat", &light, &[]));
    let b = ink(&render(&mut renderer, "Montserrat", &black, &[]));
    assert!(b as f32 > a as f32 * 1.3, "{a} {b}");
}

#[test]
fn words_not_yet_revealed_are_not_drawn() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let all = ink(&render(&mut renderer, "un deux", &style, &[]));
    let half = reveal_looks(0.5, 2, RevealEffect::Fade, style.font_size);
    let first = ink(&render(&mut renderer, "un deux", &style, &half));
    assert!(first > 0 && first < all, "{first} {all}");
    // La taille du calque ne dépend pas de l'animation : son centre ne bouge pas.
    let a = render(&mut renderer, "un deux", &style, &[]);
    let b = render(&mut renderer, "un deux", &style, &half);
    assert_eq!((a.width, a.height), (b.width, b.height));
}

#[test]
fn uppercase_and_size_change_the_measured_box() {
    let mut renderer = Renderer::new();
    let mut style = TextStyle::default();
    let small = renderer.measure_text("bonjour", &style);
    style.uppercase = true;
    let upper = renderer.measure_text("bonjour", &style);
    style.font_size *= 2.0;
    let big = renderer.measure_text("bonjour", &style);
    assert!(upper.0 > small.0, "{small:?} {upper:?}");
    assert!(big.0 > upper.0 * 1.5);
}

#[test]
fn a_rasterization_scale_of_two_doubles_the_pixels_but_not_the_layer_size() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let request = |scale| TextRequest {
        text: "x",
        style: &style,
        looks: &[],
        scale,
        animators: &[],
        extent: Default::default(),
        path: None,
    };
    let one = renderer.render_text(&request(1.0));
    let two = renderer.render_text(&request(2.0));
    assert!((two.width as f32 - one.width as f32 * 2.0).abs() <= 2.0);
    assert!((two.size.0 - one.size.0).abs() <= 1.0);
}

#[test]
fn the_raster_scale_follows_the_clip_scale_by_quarter_steps() {
    assert_eq!(raster_scale(0.5), 1.0);
    assert_eq!(raster_scale(1.0), 1.0);
    assert_eq!(raster_scale(1.1), 1.25);
    assert_eq!(raster_scale(10.0), 4.0);
}

#[test]
fn an_emoji_in_a_text_is_drawn() {
    let mut renderer = Renderer::new();
    let style = TextStyle {
        font_family: "emoji".into(),
        ..TextStyle::default()
    };
    let raster = render(&mut renderer, "🔥", &style, &[]);
    assert!(ink(&raster) > 0);
    // En couleur si le système a une police emoji en couleur (Windows, macOS ; pas toujours
    // une CI Linux minimale) : un pixel opaque dont les composantes diffèrent.
    let colored = raster
        .pixels
        .chunks(4)
        .any(|p| p[3] == 255 && (p[0] != p[1] || p[1] != p[2]));
    // Apple Color Emoji est en images PNG (sbix) : il faut la feature `png` de vello_cpu.
    if cfg!(windows) || cfg!(target_os = "macos") {
        assert!(
            colored,
            "la police emoji du système devrait être dessinée en couleur"
        );
    }
}

/// Bug trouvé avec les sous-titres (V3, partie 2) : un texte centré plus court que sa largeur
/// max était centré dans `max_width` mais dessiné dans un calque de la largeur du texte, donc
/// décalé et coupé à droite.
#[test]
fn a_short_centered_text_is_not_shifted_by_its_max_width() {
    let mut renderer = Renderer::new();
    let free = TextStyle::default();
    let wrapped = TextStyle {
        max_width: 3000.0,
        ..TextStyle::default()
    };
    let a = render(&mut renderer, "hello world", &free, &[]);
    let b = render(&mut renderer, "hello world", &wrapped, &[]);
    assert_eq!(a.width, b.width);
    // Même encre (à l'anticrénelage près) et centrée dans le calque.
    let (ia, ib) = (ink(&a) as f64, ink(&b) as f64);
    assert!((ia - ib).abs() / ia < 0.02, "{ia} / {ib}");
    let columns: Vec<usize> = (0..b.width as usize)
        .filter(|x| {
            (0..b.height as usize).any(|y| b.pixels[(y * b.width as usize + x) * 4 + 3] > 0)
        })
        .collect();
    let (left, right) = (
        columns[0],
        b.width as usize - 1 - columns[columns.len() - 1],
    );
    assert!(left.abs_diff(right) <= 2, "marges {left} et {right}");
}

// ---------------------------------------------------------------------------------------
// 0.3 : animateurs, contours et ombres multiples, texte sur un tracé
// ---------------------------------------------------------------------------------------

use editor_core::model::{Animatable, Vec2};
use editor_core::text_animators::BezierPoint;
use editor_core::text_animators::{
    AnimatorUnit, PathFrame, TextAnimator, evaluate, extent as animator_extent,
};
use editor_core::time::Flicks;

fn animated(
    renderer: &mut Renderer,
    text: &str,
    style: &TextStyle,
    animators: &[TextAnimator],
    path: Option<&PathFrame>,
) -> Raster {
    let frames: Vec<_> = animators
        .iter()
        .map(|a| evaluate(a, Flicks::ZERO))
        .collect();
    renderer.render_text(&TextRequest {
        text,
        style,
        looks: &[],
        scale: 1.0,
        animators: &frames,
        extent: animator_extent(animators),
        path,
    })
}

fn hiding(unit: AnimatorUnit, end: f32) -> TextAnimator {
    let mut a = TextAnimator::new("a");
    a.unit = unit;
    a.end = Animatable::Static(end);
    a.opacity = Animatable::Static(0.0);
    a
}

#[test]
fn an_animator_hides_only_the_units_in_its_range() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let all = ink(&animated(&mut renderer, "un deux", &style, &[], None));
    let none = ink(&animated(
        &mut renderer,
        "un deux",
        &style,
        &[hiding(AnimatorUnit::Letter, 100.0)],
        None,
    ));
    let half = ink(&animated(
        &mut renderer,
        "un deux",
        &style,
        &[hiding(AnimatorUnit::Word, 50.0)],
        None,
    ));
    assert_eq!(none, 0);
    assert!(half > 0 && half < all, "{half} {all}");
}

#[test]
fn an_animated_title_gives_the_same_pixels_with_two_renderers() {
    let mut style = TextStyle::default();
    style.stroke.enabled = true;
    style.shadow.enabled = true;
    let mut a = TextAnimator::new("a");
    a.unit = AnimatorUnit::Letter;
    a.end = Animatable::Static(60.0);
    a.position = Animatable::Static(Vec2 { x: 0.0, y: 40.0 });
    a.rotation = Animatable::Static(25.0);
    a.scale = Animatable::Static(1.4);
    a.blur = Animatable::Static(6.0);
    a.tracking = Animatable::Static(10.0);
    a.fill = Some("#FF2200".into());
    let list = [a];
    let one = animated(&mut Renderer::new(), "ANIMÉ", &style, &list, None);
    let two = animated(&mut Renderer::new(), "ANIMÉ", &style, &list, None);
    assert_eq!(one, two);
    assert!(ink(&one) > 1000);
}

#[test]
fn the_layer_size_does_not_change_while_the_animators_move() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let mut a = TextAnimator::new("a");
    a.position = Animatable::Static(Vec2 { x: 0.0, y: 200.0 });
    let moved = animated(
        &mut renderer,
        "Titre",
        &style,
        std::slice::from_ref(&a),
        None,
    );
    // Sélection vide : les lettres sont posées, mais la marge (et le calque) restent.
    let mut idle = a.clone();
    idle.end = Animatable::Static(0.0);
    let frames = [evaluate(&idle, Flicks::ZERO)];
    let rest = renderer.render_text(&TextRequest {
        text: "Titre",
        style: &style,
        looks: &[],
        scale: 1.0,
        animators: &frames,
        extent: animator_extent(std::slice::from_ref(&a)),
        path: None,
    });
    assert_eq!((moved.width, moved.height), (rest.width, rest.height));
    let measured = renderer.measure_text_with("Titre", &style, animator_extent(&[a]), None);
    assert_eq!(measured, (moved.width as f32, moved.height as f32));
}

#[test]
fn a_blurred_letter_spreads_its_ink() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let mut a = TextAnimator::new("a");
    a.blur = Animatable::Static(0.0);
    let sharp = ink(&animated(
        &mut renderer,
        "O",
        &style,
        std::slice::from_ref(&a),
        None,
    ));
    a.blur = Animatable::Static(20.0);
    let soft = ink(&animated(&mut renderer, "O", &style, &[a], None));
    assert!(soft > sharp, "{soft} {sharp}");
}

#[test]
fn extra_outlines_and_shadows_add_ink_around_the_first_ones() {
    let mut renderer = Renderer::new();
    let mut one = TextStyle::default();
    one.stroke.enabled = true;
    let mut two = one.clone();
    two.extra_strokes.push(StrokeStyle {
        enabled: true,
        color: "#FF0000".into(),
        width: 10.0,
    });
    let mut three = two.clone();
    three.extra_shadows.push(ShadowStyle {
        enabled: true,
        color: "#0000FFFF".into(),
        offset: Vec2 { x: 30.0, y: 30.0 },
        blur: 0.0,
    });
    let a = ink(&render(&mut renderer, "Titre", &one, &[]));
    let b = ink(&render(&mut renderer, "Titre", &two, &[]));
    let c = ink(&render(&mut renderer, "Titre", &three, &[]));
    assert!(b > a && c > b, "{a} {b} {c}");
}

#[test]
fn a_text_on_a_path_is_drawn_around_the_path_origin() {
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let corner = |x: f32, y: f32| BezierPoint {
        position: Vec2 { x, y },
        in_handle: Vec2::ZERO,
        out_handle: Vec2::ZERO,
    };
    // Une ligne qui monte vers la droite : le texte est penché, son calque plus haut.
    let path = PathFrame {
        points: vec![corner(-300.0, 200.0), corner(300.0, -200.0)],
        closed: false,
        offset: 0.0,
    };
    let straight = render(&mut renderer, "en pente", &style, &[]);
    let sloped = animated(&mut renderer, "en pente", &style, &[], Some(&path));
    assert!(ink(&sloped) > 0);
    assert!(sloped.height > straight.height);
    let again = animated(&mut Renderer::new(), "en pente", &style, &[], Some(&path));
    assert_eq!(sloped, again);
}

#[test]
fn the_baseline_is_measured_on_the_font_below_the_middle_of_one_line() {
    let mut renderer = Renderer::new();
    let style = TextStyle {
        font_size: 100.0,
        ..Default::default()
    };
    let one = renderer.measure_baseline("Hxg", &style);
    // Sous le milieu d'une ligne (l'ascendante dépasse la descendante), dans la ligne.
    assert!(one > 5.0 && one < 50.0, "{one}");
    // Deux lignes : la PREMIÈRE ligne compte, donc la ligne de base remonte d'une demi-ligne.
    let two = renderer.measure_baseline("Hxg\nHxg", &style);
    let (_, h1) = renderer.measure_text("Hxg", &style);
    let (_, h2) = renderer.measure_text("Hxg\nHxg", &style);
    assert!((one - two - (h2 - h1) / 2.0).abs() < 1.0, "{one} {two}");
}

/// La plus large bande de colonnes sans encre entre la première et la dernière colonne encrée.
fn widest_gap(raster: &Raster) -> u32 {
    let inked = |x: u32| {
        (0..raster.height).any(|y| raster.pixels[((y * raster.width + x) * 4 + 3) as usize] > 0)
    };
    let columns: Vec<bool> = (0..raster.width).map(inked).collect();
    let (first, last) = (
        columns.iter().position(|c| *c).unwrap_or(0),
        columns.iter().rposition(|c| *c).unwrap_or(0),
    );
    let (mut best, mut run) = (0, 0);
    for c in &columns[first..=last] {
        run = if *c { 0 } else { run + 1 };
        best = best.max(run);
    }
    best
}

#[test]
fn a_grown_active_word_keeps_the_space_before_it() {
    // Mot actif d'un sous-titre karaoké : « MODÈLE. » agrandi de 30 % ne mange plus l'espace
    // (« TONMODÈLE. » vu à l'export le 2026-12-01).
    let mut renderer = Renderer::new();
    let style = TextStyle::default();
    let rest = widest_gap(&animated(&mut renderer, "TON MODÈLE.", &style, &[], None));
    let mut grow = TextAnimator::new("actif");
    grow.unit = AnimatorUnit::Word;
    grow.start = Animatable::Static(50.0);
    grow.end = Animatable::Static(100.0);
    grow.scale = Animatable::Static(1.3);
    let active = widest_gap(&animated(
        &mut renderer,
        "TON MODÈLE.",
        &style,
        &[grow],
        None,
    ));
    assert!(rest >= 10, "{rest}");
    assert!(
        active + 2 >= rest,
        "space before the active word: {active} px, {rest} px at rest"
    );
}
