// Effets d'image « par pixel » d'un clip (0.5, repris de V6). Chaque passe lit une texture
// Rgba16Float en lumière linéaire, alpha prémultiplié, et écrit dans une autre de même taille.
// Le flou gaussien et le flou de mouvement passent par blur.wgsl.

struct Params {
    // Largeur, hauteur de la texture, puis leurs inverses.
    size: vec4<f32>,
    // Valeurs de l'effet (voir le commentaire de chaque point d'entrée).
    v: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Un seul triangle qui couvre toute la texture cible.
@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> VsOut {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    var out: VsOut;
    out.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn sample_at(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(src, samp, uv, 0.0);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Couleur droite (non prémultipliée) d'un échantillon.
fn straight(c: vec4<f32>) -> vec3<f32> {
    return select(c.rgb / max(c.a, 1e-6), vec3<f32>(0.0), c.a <= 1e-6);
}

// --- Correction colorimétrique, en lumière linéaire ---
// v0 = (exposition, contraste, hautes lumières, ombres), v1 = (saturation, vibrance,
// température, teinte), v2 = (fondu, teinte des ombres°, teinte des hautes lumières°,
// quantité du virage), v3.x = noir et blanc.
fn hue_rgb(deg: f32) -> vec3<f32> {
    let h = deg / 60.0;
    let r = abs(h - 3.0) - 1.0;
    let g = 2.0 - abs(h - 2.0);
    let b = 2.0 - abs(h - 4.0);
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn unit_luma(c: vec3<f32>) -> vec3<f32> {
    return c / max(luma(c), 1e-3);
}

@fragment
fn fs_color(in: VsOut) -> @location(0) vec4<f32> {
    let src_c = sample_at(in.uv);
    var c = straight(src_c);
    // Exposition et balance des blancs.
    c = c * exp2(p.v[0].x);
    let t = p.v[1].z;
    let tint = p.v[1].w;
    c = c * vec3<f32>(exp2(0.4 * t + 0.15 * tint), exp2(-0.3 * tint), exp2(-0.4 * t + 0.15 * tint));
    // Contraste autour du gris moyen (0,18).
    c = vec3<f32>(0.18) * pow(max(c, vec3<f32>(1e-6)) / 0.18, vec3<f32>(exp2(p.v[0].y)));
    // Hautes lumières et ombres, pondérées par la luminance.
    let l0 = luma(c);
    let w_shadow = 1.0 - smoothstep(0.0, 0.35, l0);
    let w_high = smoothstep(0.35, 1.0, l0);
    c = c * exp2(p.v[0].w * w_shadow + p.v[0].z * w_high);
    // Saturation et vibrance (la vibrance épargne ce qui est déjà saturé).
    let l1 = luma(c);
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let sat = select((mx - mn) / mx, 0.0, mx <= 1e-6);
    c = vec3<f32>(l1) + (c - vec3<f32>(l1)) * (1.0 + p.v[1].x + p.v[1].y * (1.0 - clamp(sat, 0.0, 1.0)));
    // Noirs relevés.
    c = c * (1.0 - p.v[2].x) + vec3<f32>(p.v[2].x * 0.08);
    // Virage partiel des ombres et des hautes lumières.
    let l2 = luma(max(c, vec3<f32>(0.0)));
    let ws = 1.0 - smoothstep(0.0, 0.4, l2);
    let wh = smoothstep(0.2, 1.0, l2);
    c = c * mix(vec3<f32>(1.0), unit_luma(hue_rgb(p.v[2].y)), p.v[2].w * ws * 0.6);
    c = c * mix(vec3<f32>(1.0), unit_luma(hue_rgb(p.v[2].z)), p.v[2].w * wh * 0.6);
    // Noir et blanc.
    c = mix(c, vec3<f32>(luma(c)), p.v[3].x);
    // Ramené dans 0..1 (image SDR) : un effet suivant (vignette) agit sur ce qu'on voit.
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(c * src_c.a, src_c.a);
}

// --- Vignette. v0 = (quantité, rayon, douceur, rondeur), v1.x = rapport largeur / hauteur ---
@fragment
fn fs_vignette(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let q = in.uv * 2.0 - vec2<f32>(1.0);
    // Rondeur 1 : un cercle (l'axe long est étiré) ; 0 : la forme du cadre.
    let scale = vec2<f32>(mix(1.0, p.v[1].x, p.v[0].w), 1.0);
    let d = length(q * scale) / length(scale);
    let radius = p.v[0].y;
    let soft = p.v[0].z;
    let start = radius * (1.0 - soft);
    let end = radius + 0.3 * soft + 0.05;
    let k = smoothstep(start, end, d);
    return vec4<f32>(c.rgb * (1.0 - p.v[0].x * k), c.a);
}

// --- Flash : mélange vers une couleur. v0 = (r, g, b linéaires, quantité) ---
@fragment
fn fs_flash(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    return vec4<f32>(mix(c.rgb, p.v[0].rgb * c.a, p.v[0].w), c.a);
}

// --- Mouvement d'un calque d'effets (0.6-F) sur l'image composée : v0 = (décalage x, y en
// pixels de texture, rotation en radians sens horaire, échelle x), v1.x = échelle y. On cherche,
// pour chaque pixel, le point de l'image d'origine qui y arrive ; hors de l'image : noir opaque
// (le fond de la séquence) ---
@fragment
fn fs_transform(in: VsOut) -> @location(0) vec4<f32> {
    let size = p.size.xy;
    let q = in.uv * size - 0.5 * size - p.v[0].xy;
    // Rotation inverse (repère y vers le bas : sens horaire à l'écran).
    let c = cos(p.v[0].z);
    let s = sin(p.v[0].z);
    let unrotated = vec2<f32>(c * q.x + s * q.y, -s * q.x + c * q.y);
    let back = unrotated / vec2<f32>(p.v[0].w, p.v[1].x);
    let uv = (back + 0.5 * size) * p.size.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return sample_at(uv);
}

// --- Coins (0.6.4) : perspective. v0 à v2.x = homographie INVERSE (9 nombres, par lignes) qui
// envoie un pixel de la texture vers le point de l'image d'origine qui s'y dessine ; v2.y = 1
// si le quadrilatère est valide (0 : on efface tout) ; v2.zw, v3.xy = (x, y, largeur,
// hauteur) de l'image d'origine dans la texture. Hors de l'image : transparent. Le bord est
// adouci sur un pixel ---
@fragment
fn fs_corner_pin(in: VsOut) -> @location(0) vec4<f32> {
    if (p.v[2].y < 0.5) {
        return vec4<f32>(0.0);
    }
    let size = p.size.xy;
    let x = in.uv.x * size.x;
    let y = in.uv.y * size.y;
    let w = p.v[1].z * x + p.v[1].w * y + p.v[2].x;
    if (w <= 1e-6) {
        return vec4<f32>(0.0);
    }
    let sx = (p.v[0].x * x + p.v[0].y * y + p.v[0].z) / w;
    let sy = (p.v[0].w * x + p.v[1].x * y + p.v[1].y) / w;
    let x0 = p.v[2].z;
    let y0 = p.v[2].w;
    let x1 = x0 + p.v[3].x;
    let y1 = y0 + p.v[3].y;
    let edge = min(min(sx - x0, x1 - sx), min(sy - y0, y1 - sy));
    let coverage = clamp(edge + 0.5, 0.0, 1.0);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    // Échantillon pris dans l'image d'origine (jamais dans la marge transparente).
    let inside = clamp(vec2<f32>(sx, sy), vec2<f32>(x0 + 0.5, y0 + 0.5), vec2<f32>(x1 - 0.5, y1 - 0.5));
    return sample_at(inside * p.size.zw) * coverage;
}
