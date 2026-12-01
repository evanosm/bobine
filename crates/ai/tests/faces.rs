//! YuNet sur une vraie image : portrait d'Abraham Lincoln (Alexander Gardner, 1863, domaine
//! public, `fixtures/SOURCE.md`) posé sur un fond gris de 320 × 180, comme une image 16:9
//! réduite pour l'analyse.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::faces::{Detector, Follow, Scanner, follow};

const W: usize = 320;
const H: usize = 180;

/// Le portrait (niveaux de gris) : largeur, hauteur, pixels.
fn portrait() -> (usize, usize, Vec<u8>) {
    let bytes = include_bytes!("fixtures/portrait-lincoln-1863.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes[..]))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    pixels.truncate(info.buffer_size());
    (info.width as usize, info.height as usize, pixels)
}

/// Image BGR 320 × 180 avec le portrait posé à `left`, en haut à `top`.
fn frame(left: usize, top: usize) -> Vec<u8> {
    let (pw, ph, gray) = portrait();
    let mut bgr = vec![120u8; W * H * 3];
    for y in 0..ph.min(H - top) {
        for x in 0..pw.min(W - left) {
            let v = gray[y * pw + x];
            let at = ((y + top) * W + x + left) * 3;
            bgr[at..at + 3].copy_from_slice(&[v, v, v]);
        }
    }
    bgr
}

#[test]
fn yunet_finds_the_face_of_a_portrait_where_it_is() {
    let detector = Detector::new(W as u32, H as u32).unwrap();
    let (pw, _, _) = portrait();
    for left in [20, 180] {
        let faces = detector.detect(&frame(left, 10)).unwrap();
        assert_eq!(faces.len(), 1, "un visage à {left} px : {faces:?}");
        let face = faces[0];
        let middle = (left as f32 + pw as f32 / 2.0) / W as f32;
        assert!(
            (face.x - middle).abs() < 0.06,
            "centre {} pour {middle}",
            face.x
        );
        // Yeux au-dessus de la bouche, dans la boîte.
        assert!(face.eyes < face.mouth[1] && face.eyes > face.y - face.h / 2.0);
        assert!(face.score > 0.8);
    }
}

#[test]
fn an_empty_picture_has_no_face() {
    let detector = Detector::new(W as u32, H as u32).unwrap();
    assert!(detector.detect(&vec![120u8; W * H * 3]).unwrap().is_empty());
}

#[test]
fn a_scanned_face_that_moves_is_followed_as_one_person() {
    let mut scanner = Scanner::new(W as u32, H as u32, 0).unwrap();
    for n in 0..10 {
        scanner.push(&frame(20 + n * 15, 10)).unwrap();
    }
    let faces = scanner.finish();
    let picks = follow(&faces, Follow::Auto, None);
    assert_eq!(picks.len(), 10);
    assert!(picks.iter().all(|p| p.is_some_and(|s| s.person == 0)));
    assert!(picks[9].unwrap().face.x > picks[0].unwrap().face.x + 0.3);
}

/// Banc (ignoré) : `BOBINE_FACES_JSON=<sortie de --detect-faces>` : combien de personnes et
/// d'images suivies le recadrage trouve sur une vraie analyse.
#[test]
#[ignore]
fn follow_on_a_real_analysis() {
    let Ok(path) = std::env::var("BOBINE_FACES_JSON") else {
        return;
    };
    let faces: editor_ai::faces::Faces =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let people = editor_ai::faces::people(&faces);
    let count = people
        .iter()
        .flatten()
        .map(|(p, _)| p + 1)
        .max()
        .unwrap_or(0);
    let picks = follow(&faces, Follow::Auto, None);
    let followed = picks.iter().filter(|p| p.is_some()).count();
    println!(
        "{} images, {count} personnes, {followed} images suivies",
        picks.len()
    );
}
