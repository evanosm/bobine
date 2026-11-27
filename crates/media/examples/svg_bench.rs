//! Mesures du lot 0.6-D : lecture d'un SVG, rastérisation à plusieurs tailles, décomposition.
//! `cargo run -p editor-media --release --example svg_bench -- [fichier.svg]` (sans fichier : un
//! SVG de 500 éléments généré, 50 groupes de 9 tracés).

use std::time::Instant;

fn generated() -> String {
    let mut svg =
        String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 500">"#);
    for g in 0..50 {
        let (x, y) = ((g % 10) * 100, (g / 10) * 100);
        svg.push_str("<g>");
        for i in 0..9 {
            let (cx, cy) = (x + 10 + (i % 3) * 30, y + 10 + (i / 3) * 30);
            svg.push_str(&format!(
                r##"<circle cx="{cx}" cy="{cy}" r="9" fill="#{:02X}4080" stroke="#000" stroke-width="2"/>"##,
                g * 5
            ));
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    svg
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let data = match std::env::args().nth(1) {
        Some(path) => std::fs::read(path).expect("fichier lisible"),
        None => generated().into_bytes(),
    };
    let start = Instant::now();
    let svg = editor_media::parse_svg(&data).expect("SVG accepté");
    println!("lecture : {:.2} ms ({:?})", ms(start), svg.info);
    let (w, h) = svg.size();
    for side in [1920u32, 3840, 8192] {
        let scale = side as f32 / w.max(h);
        let start = Instant::now();
        let image = svg
            .render((w * scale) as u32, (h * scale) as u32)
            .expect("image");
        println!(
            "rendu {} × {} : {:.2} ms",
            image.width,
            image.height,
            ms(start)
        );
    }
    let start = Instant::now();
    let layers = svg.decompose(1920.0 / w, 256);
    println!(
        "décomposition : {:.2} ms, {} calques",
        ms(start),
        layers.len()
    );
}
